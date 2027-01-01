//! Record directly into a host frame without a window, adapter or wallpaper renderer.
use super::{Drawing, Frame, OpticalModel, Size, ink::Brush, stack::Stack};
use std::{fmt, io};
use wgpu::{
    CommandEncoder, Device, Features, Queue, TextureDimension, TextureFormat, TextureSampleType,
    TextureUsages, TextureView,
};

/// An opaque source owned by the host. A different view always invalidates
/// cached pixels, even when both views refer to the same texture.
#[derive(Clone, Copy, Debug)]
pub struct Backdrop<'a> {
    view: &'a TextureView,
    revision: Option<u64>,
}

impl<'a> Backdrop<'a> {
    /// Rebuild the backdrop-dependent layers on every frame. Use this for
    /// live video, a game scene or a source with no reliable change counter.
    pub fn dynamic(view: &'a TextureView) -> Self {
        Self {
            view,
            revision: None,
        }
    }

    /// Reuse pixels while this view and revision stay the same. Change the
    /// revision whenever the host writes different pixels into the same view.
    /// The number only needs to differ from the last successful encode.
    pub fn versioned(view: &'a TextureView, revision: u64) -> Self {
        Self {
            view,
            revision: Some(revision),
        }
    }
}

/// A host frame rejected before any GPU commands or queue writes are issued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ComposeError {
    /// A zero-sized window should skip rendering until it is visible again.
    EmptyFrame,
    /// The scale must be finite and at least 0.001 pixels per point.
    InvalidScale,
    /// Two views of one texture cannot be used as input and output.
    AliasedTextures,
    /// The source must have one 2D layer, one mip and one sample.
    SourceShape,
    /// The destination must have one 2D layer, one mip and one sample.
    TargetShape,
    /// Source dimensions differ from the physical size of the drawing.
    SourceSize { expected: Size, actual: Size },
    /// Destination dimensions differ from the physical size of the drawing.
    TargetSize { expected: Size, actual: Size },
    /// The source needs TEXTURE_BINDING usage.
    SourceUsage,
    /// The destination needs a persistent RENDER_ATTACHMENT.
    TargetUsage,
    /// The source format cannot be sampled with a filtering float sampler.
    SourceFormat(TextureFormat),
    /// The destination format must match the compositor's pipeline.
    TargetFormat {
        expected: TextureFormat,
        actual: TextureFormat,
    },
}

impl fmt::Display for ComposeError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyFrame => out.write_str("the drawing has a zero dimension"),
            Self::InvalidScale => out.write_str("scale must be finite and at least 0.001"),
            Self::AliasedTextures => {
                out.write_str("source and cover textures must be separate from the target")
            }
            Self::SourceShape => out.write_str("source must be 2D with one layer, mip and sample"),
            Self::TargetShape => out.write_str("target must be 2D with one layer, mip and sample"),
            Self::SourceSize { expected, actual } => {
                write!(out, "expected source size {expected:?}, got {actual:?}")
            }
            Self::TargetSize { expected, actual } => {
                write!(out, "expected target size {expected:?}, got {actual:?}")
            }
            Self::SourceUsage => out.write_str("source requires TEXTURE_BINDING usage"),
            Self::TargetUsage => {
                out.write_str("target requires non-transient RENDER_ATTACHMENT usage")
            }
            Self::SourceFormat(format) => {
                write!(out, "source format {format:?} is not filterable float")
            }
            Self::TargetFormat { expected, actual } => {
                write!(out, "expected target format {expected:?}, got {actual:?}")
            }
        }
    }
}

impl std::error::Error for ComposeError {}

/// Glass and vector content in a host-owned wgpu render loop.
///
/// Keeps pipelines, a glyph atlas and intermediate layers between submissions.
/// The host controls input, scheduling, source rendering, submission and
/// presentation. No adapter lookup, window, wallpaper or timestamp queries
/// are needed. Use one compositor per independently recorded output.
pub struct Compositor {
    device: Device,
    features: Features,
    format: TextureFormat,
    stack: Stack,
    revision: Option<u64>,
}

impl Compositor {
    /// Borrow the parsed faces used by this compositor for CPU text layout.
    pub fn text_metrics(&self) -> &super::TextMetrics {
        self.stack.text_metrics()
    }

    /// Load the Windows Segoe UI faces. Returns an I/O error when the fonts
    /// are unavailable. Use [Self::with_fonts] to supply your own fonts.
    pub fn new(device: &Device, format: TextureFormat) -> io::Result<Self> {
        let [regular, semibold] = super::segoe_ui()?;
        Self::with_fonts(device, format, regular, semibold)
    }

    /// Construct pipelines for an RGBA8 or BGRA8 sRGB destination.
    /// The device must support the standard wgpu limits. Invalid formats
    /// and malformed fonts are rejected before creating any GPU resources.
    pub fn with_fonts(
        device: &Device,
        format: TextureFormat,
        regular: Vec<u8>,
        semibold: Vec<u8>,
    ) -> io::Result<Self> {
        if !matches!(
            format,
            TextureFormat::Rgba8UnormSrgb | TextureFormat::Bgra8UnormSrgb
        ) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Compositor requires Rgba8UnormSrgb or Bgra8UnormSrgb",
            ));
        }
        let ink = Brush::new(device, format, regular, semibold)?;
        Ok(Self {
            device: device.clone(),
            features: device.features(),
            format,
            stack: Stack::new(device, format, ink),
            revision: None,
        })
    }

    /// Append the composition after the host has recorded its backdrop.
    /// The destination receives the whole frame. The wallpaper key in
    /// [Drawing] is ignored. Additional host passes can follow on the same
    /// encoder. Submit before encoding the next frame with this compositor,
    /// since uploads and retained layers are reused. If a recorded frame is
    /// discarded, call [Self::release_targets] before recording a new one.
    ///
    /// Supply default views of distinct 2D textures with the drawing's
    /// physical size, one mip, one layer and one sample. The source must
    /// support filterable float sampling and the destination must be a
    /// persistent render attachment in the constructor's format. All
    /// resources, the encoder and queue must belong to the same device.
    /// Covers must not sample the destination texture.
    ///
    /// [ComposeError] covers the drawing dimensions, scale and parent texture
    /// descriptors. wgpu does not expose a view's descriptor here. The host
    /// is responsible for matching view formats, usage, device and lifetime.
    pub fn encode(
        &mut self,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        source: Backdrop<'_>,
        target: &TextureView,
        drawing: &Drawing,
    ) -> Result<(), ComposeError> {
        self.validate(source.view, target, drawing)?;
        self.stack.encode(
            &self.device,
            queue,
            encoder,
            drawing,
            Frame {
                content: source.view,
                target,
                size: drawing.size,
                scale: drawing.scale,
                content_changed: source.revision.is_none() || source.revision != self.revision,
            },
            &mut (),
        );
        self.revision = source.revision;
        Ok(())
    }

    fn validate(
        &self,
        source: &TextureView,
        target: &TextureView,
        drawing: &Drawing,
    ) -> Result<(), ComposeError> {
        use ComposeError::*;
        let expected = drawing.size;
        if expected.0 == 0 || expected.1 == 0 {
            return Err(EmptyFrame);
        }
        if !drawing.scale.is_finite() || drawing.scale < 0.001 {
            return Err(InvalidScale);
        }
        let src = source.texture();
        let dst = target.texture();
        if src == dst || drawing.planes().any(|(_, ink)| ink.aliases(dst)) {
            return Err(AliasedTextures);
        }
        for (tex, shape_error) in [(src, SourceShape), (dst, TargetShape)] {
            if tex.dimension() != TextureDimension::D2
                || tex.depth_or_array_layers() != 1
                || tex.sample_count() != 1
                || tex.mip_level_count() != 1
            {
                return Err(shape_error);
            }
        }
        let actual = (src.width(), src.height());
        if actual != expected {
            return Err(SourceSize { expected, actual });
        }
        let actual = (dst.width(), dst.height());
        if actual != expected {
            return Err(TargetSize { expected, actual });
        }
        if !src.usage().contains(TextureUsages::TEXTURE_BINDING) {
            return Err(SourceUsage);
        }
        if !dst.usage().contains(TextureUsages::RENDER_ATTACHMENT)
            || dst.usage().contains(TextureUsages::TRANSIENT_ATTACHMENT)
        {
            return Err(TargetUsage);
        }
        if src.format().sample_type(None, Some(self.features))
            != Some(TextureSampleType::Float { filterable: true })
        {
            return Err(SourceFormat(src.format()));
        }
        if dst.format() != self.format {
            return Err(TargetFormat {
                expected: self.format,
                actual: dst.format(),
            });
        }
        Ok(())
    }

    /// Select the filtered backdrop resolution for all current and future layers.
    pub fn set_backdrop_scale(&mut self, scale: super::BackdropScale) {
        self.stack.set_backdrop_scale(scale);
    }

    /// Current filtered backdrop resolution.
    pub fn backdrop_scale(&self) -> super::BackdropScale {
        self.stack.backdrop_scale()
    }

    /// Select the response for all current and future layers.
    pub fn set_optical_model(&mut self, model: OpticalModel) {
        self.stack.set_optical_model(model);
    }

    /// Current optical model.
    pub fn optical_model(&self) -> OpticalModel {
        self.stack.optical_model()
    }

    /// Free upper layers while preserving the base backdrop cache.
    pub fn release_overlay(&mut self) {
        self.stack.release_overlay();
    }

    /// Drop references to the source and all size-dependent textures.
    /// Resize is also handled automatically on the next successful encode.
    pub fn release_targets(&mut self) {
        self.stack.release_targets();
        self.revision = None;
    }
}

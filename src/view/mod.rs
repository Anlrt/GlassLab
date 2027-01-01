//! Small renderer shared by the standalone lab and offscreen integration tests.
//! No window, controller or event loop is created here.
mod composition;
mod cover;
mod frost;
mod grouping;
mod host;
mod ink;
mod measure;
mod native;
mod profiling;
mod stack;
use crate::optics::{Appearance, Scene};
pub use composition::{Composition, Group};
pub use cover::{Cover, CoverCache};
pub use frost::BackdropScale;
pub use grouping::GlassGrouping;
pub use host::{Backdrop, ComposeError, Compositor};
pub use ink::{Canvas, Ink};
pub use measure::TextMetrics;
pub use native::{Frame, OpticalModel, Renderer};
pub use profiling::GpuPhase;
use std::io;
use std::path::Path;
use wgpu::*;

pub type Size = (u32, u32);
pub const RGBA: TextureFormat = TextureFormat::Rgba8UnormSrgb;

pub fn instance() -> Instance {
    let mut desc = InstanceDescriptor::new_without_display_handle_from_env();
    if std::env::var_os("WGPU_BACKEND").is_none() {
        desc.backends = Backends::DX12 | Backends::VULKAN;
    }
    Instance::new(desc)
}
pub struct Gpu {
    pub device: Device,
    pub queue: Queue,
    pub adapter: Adapter,
    pub name: String,
}
impl Gpu {
    pub fn new(inst: &Instance, surface: Option<&Surface>) -> io::Result<Self> {
        Self::request(inst, surface, Features::empty())
    }

    /// Opt in to half-precision colour composition on devices that support it.
    /// Inspect `device.features()` for `SHADER_F16` to check the negotiated path.
    /// Geometry and optics always use full precision.
    pub fn with_half_color(inst: &Instance, surface: Option<&Surface>) -> io::Result<Self> {
        Self::request(inst, surface, Features::SHADER_F16)
    }

    /// Request optional timestamp support for offscreen diagnostics only.
    pub fn for_profiling(inst: &Instance) -> io::Result<Self> {
        Self::request(
            inst,
            None,
            Features::TIMESTAMP_QUERY | Features::TIMESTAMP_QUERY_INSIDE_ENCODERS,
        )
    }

    fn request(inst: &Instance, surface: Option<&Surface>, optional: Features) -> io::Result<Self> {
        let dx = pollster::block_on(inst.enumerate_adapters(Backends::DX12))
            .into_iter()
            .find(|a| {
                a.get_info().device_type != DeviceType::Cpu
                    && surface.is_none_or(|s| a.is_surface_supported(s))
            });
        let adapter = match dx {
            Some(a) => a,
            None => pollster::block_on(inst.request_adapter(&RequestAdapterOptions {
                compatible_surface: surface,
                ..Default::default()
            }))
            .map_err(io::Error::other)?,
        };
        let name = format!("{:?}", adapter.get_info().backend).to_uppercase();
        let request = |features| {
            pollster::block_on(adapter.request_device(&DeviceDescriptor {
                memory_hints: MemoryHints::MemoryUsage,
                required_features: features,
                ..Default::default()
            }))
        };
        let (device, queue) = if !optional.is_empty() && adapter.features().contains(optional) {
            let extra = if optional.contains(Features::TIMESTAMP_QUERY) {
                adapter.features() & Features::TIMESTAMP_QUERY_INSIDE_PASSES
            } else {
                Features::empty()
            };
            request(optional | extra)
                .or_else(|err| {
                    if extra.is_empty() {
                        Err(err)
                    } else {
                        request(optional)
                    }
                })
                .or_else(|_| request(Features::empty()))
        } else {
            request(Features::empty())
        }
        .map_err(io::Error::other)?;
        Ok(Self {
            device,
            queue,
            adapter,
            name,
        })
    }
    pub fn wait(&self) {
        self.device
            .poll(PollType::wait_indefinitely())
            .expect("wait for GPU");
    }
}

struct ImageTarget {
    texture: Texture,
    view: TextureView,
}
fn texture(
    device: &Device,
    size: Size,
    format: TextureFormat,
    usage: TextureUsages,
) -> ImageTarget {
    let texture = device.create_texture(&TextureDescriptor {
        label: None,
        size: Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    ImageTarget { texture, view }
}
fn attachment(view: &TextureView, load: LoadOp<Color>) -> RenderPassColorAttachment<'_> {
    RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: Operations {
            load,
            store: StoreOp::Store,
        },
    }
}

pub struct Studio {
    stack: stack::Stack,
    backdrop: Option<ImageTarget>,
    paper: RenderPipeline,
    params: Buffer,
    group: BindGroup,
    cache: Option<u32>,
    pending_photo: Option<image::RgbaImage>,
    has_photo: bool,
}
fn segoe_ui() -> io::Result<[Vec<u8>; 2]> {
    let dir = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "C:/Windows".into())
        .join("Fonts");
    Ok([
        std::fs::read(dir.join("segoeui.ttf"))?,
        std::fs::read(dir.join("seguisb.ttf"))?,
    ])
}

impl Studio {
    /// Borrow the parsed faces used by this studio for CPU text layout.
    pub fn text_metrics(&self) -> &TextMetrics {
        self.stack.text_metrics()
    }

    /// Convenience constructor for the Windows lab. Requires the system Segoe UI fonts.
    /// Use [`Self::with_fonts`] to provide your own fonts or handle invalid input.
    pub fn new(device: &Device, format: TextureFormat) -> Self {
        let [regular, semibold] = segoe_ui().expect("Segoe UI font unavailable");
        Self::with_fonts(device, format, regular, semibold).expect("Invalid Studio format or fonts")
    }

    /// Create a studio using two complete font files supplied by the host.
    /// No system font lookup or filesystem access is performed. The semibold
    /// face is used for bold labels and [`Canvas::reveal_text`].
    ///
    /// Returns [`io::ErrorKind::InvalidInput`] for a non-sRGB target or
    /// [`io::ErrorKind::InvalidData`] for an unreadable font. Both faces are
    /// parsed before allocating graphics resources.
    pub fn with_fonts(
        device: &Device,
        format: TextureFormat,
        regular: Vec<u8>,
        semibold: Vec<u8>,
    ) -> io::Result<Self> {
        if !format.is_srgb() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Studio requires an sRGB target",
            ));
        }
        let ink = ink::Brush::new(device, format, regular, semibold)?;
        let code = concat!(
            include_str!("wall.wgsl"),
            "\n",
            include_str!("ridgeline.wgsl"),
            "\n",
            include_str!("paper.wgsl")
        );
        let module = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Satin"),
            source: ShaderSource::Wgsl(code.into()),
        });
        let paper = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("Backdrop"),
            layout: None,
            vertex: VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(RGBA.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let params = device.create_buffer(&BufferDescriptor {
            label: None,
            size: 16,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group =
            Self::wallpaper_group(device, &paper, &params, &Self::blank(device, (1, 1)).view);
        Ok(Self {
            stack: stack::Stack::new(device, format, ink),
            backdrop: None,
            paper,
            params,
            group,
            cache: None,
            pending_photo: None,
            has_photo: false,
        })
    }
    fn wallpaper_group(
        device: &Device,
        paper: &RenderPipeline,
        params: &Buffer,
        photo: &TextureView,
    ) -> BindGroup {
        let sampler = device.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        device.create_bind_group(&BindGroupDescriptor {
            label: Some("Background and optional photo"),
            layout: &paper.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(photo),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(&sampler),
                },
            ],
        })
    }
    fn blank(device: &Device, size: Size) -> ImageTarget {
        texture(
            device,
            size,
            RGBA,
            TextureUsages::TEXTURE_BINDING
                | TextureUsages::RENDER_ATTACHMENT
                | TextureUsages::COPY_DST,
        )
    }
    pub fn photo(&mut self, path: &Path) -> Result<(), image::ImageError> {
        let mut reader = image::ImageReader::open(path)?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(256 << 20);
        reader.limits(limits);
        self.pending_photo = Some(reader.decode()?.into_rgba8());
        self.cache = None;
        Ok(())
    }
    /// Free the optional intermediate textures and its dependent GPU resources.
    /// A later frame with accents recreates them on demand.
    pub fn release_overlay(&mut self) {
        self.stack.release_overlay();
    }
    /// Release all resolution-dependent targets. Keep the imported photo,
    /// font atlas and pipelines so a visible frame can be rebuilt on demand.
    pub fn release_targets(&mut self) {
        self.stack.release_targets();
        self.backdrop = None;
        self.cache = None;
    }
    /// Select the filtered backdrop resolution for all current and future layers.
    pub fn set_backdrop_scale(&mut self, scale: BackdropScale) {
        self.stack.set_backdrop_scale(scale);
    }

    /// Current filtered backdrop resolution.
    pub fn backdrop_scale(&self) -> BackdropScale {
        self.stack.backdrop_scale()
    }

    /// Select a shading model for the entire composition, including future
    /// layers. The material profile, cached wallpaper and geometry survive.
    pub fn set_optical_model(&mut self, model: OpticalModel) {
        self.stack.set_optical_model(model);
    }

    pub fn optical_model(&self) -> OpticalModel {
        self.stack.optical_model()
    }

    pub fn draw(&mut self, gpu: &Gpu, target: &TextureView, frame: &Drawing) {
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        self.encode(gpu, &mut encoder, target, frame);
        gpu.queue.submit([encoder.finish()]);
    }
    /// Record the scene into a caller-owned encoder. Submit it before using
    /// this Studio again, as the next frame may reuse its GPU buffers.
    pub fn encode(
        &mut self,
        gpu: &Gpu,
        encoder: &mut CommandEncoder,
        target: &TextureView,
        frame: &Drawing,
    ) {
        self.encode_traced(gpu, encoder, target, frame, &mut ());
    }

    fn encode_traced(
        &mut self,
        gpu: &Gpu,
        encoder: &mut CommandEncoder,
        target: &TextureView,
        frame: &Drawing,
        trace: &mut impl profiling::Trace,
    ) {
        let Gpu { device, queue, .. } = gpu;
        let size = frame.size;
        let key = frame.backdrop;
        if self
            .backdrop
            .as_ref()
            .is_some_and(|img| (img.texture.width(), img.texture.height()) != size)
        {
            self.release_targets();
        }
        let backdrop = self
            .backdrop
            .get_or_insert_with(|| Self::blank(device, size));
        let dirty = self.cache != Some(key);
        if dirty {
            if key == 3
                && let Some(photo) = self.pending_photo.take()
            {
                let source = texture(
                    device,
                    photo.dimensions(),
                    RGBA,
                    TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                );
                queue.write_texture(
                    source.texture.as_image_copy(),
                    photo.as_raw(),
                    TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(4 * photo.width()),
                        rows_per_image: None,
                    },
                    source.texture.size(),
                );
                self.group = Self::wallpaper_group(device, &self.paper, &self.params, &source.view);
                self.has_photo = true;
            }
            queue.write_buffer(
                &self.params,
                0,
                bytemuck::cast_slice(&[
                    size.0 as f32,
                    size.1 as f32,
                    key as f32,
                    self.has_photo as u8 as f32,
                ]),
            );
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("Static background"),
                color_attachments: &[Some(attachment(
                    &backdrop.view,
                    LoadOp::Clear(Color::BLACK),
                ))],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.paper);
            pass.set_bind_group(0, &self.group, &[]);
            pass.draw(0..3, 0..1);
            drop(pass);
            trace.mark(encoder, GpuPhase::Background);
            self.cache = Some(key);
        }
        self.stack.encode(
            device,
            queue,
            encoder,
            frame,
            Frame {
                content: &backdrop.view,
                target,
                size,
                scale: frame.scale,
                content_changed: dirty,
            },
            trace,
        );
    }

    /// Compose over an opaque, filterable, single-sample 2D texture of the
    /// drawing's physical size. This bypasses wallpaper synthesis. Use a
    /// separate destination and set `changed` after updating the same view.
    pub fn draw_over(
        &mut self,
        gpu: &Gpu,
        target: &TextureView,
        frame: &Drawing,
        content: &TextureView,
        changed: bool,
    ) {
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        self.encode_over(gpu, &mut encoder, target, frame, content, changed);
        gpu.queue.submit([encoder.finish()]);
    }

    /// As in [Self::draw_over], but append to the caller's command encoder.
    /// Submit before recording another frame with this studio.
    pub fn encode_over(
        &mut self,
        gpu: &Gpu,
        encoder: &mut CommandEncoder,
        target: &TextureView,
        frame: &Drawing,
        content: &TextureView,
        changed: bool,
    ) {
        // Do not pin a full-screen procedural texture while using external input.
        self.backdrop = None;
        self.cache = None;
        self.stack.encode(
            &gpu.device,
            &gpu.queue,
            encoder,
            frame,
            Frame {
                content,
                target,
                size: frame.size,
                scale: frame.scale,
                content_changed: changed,
            },
            &mut (),
        );
    }
}
/// A glass pass followed by flat controls. Later layers see both parts.
#[derive(Default)]
pub struct OpticalLayer {
    pub scene: Scene,
    pub ink: Canvas,
}

/// One immutable snapshot, ordered from the background toward the viewer.
pub struct Drawing {
    pub size: Size,
    pub scale: f32,
    pub scene: Scene,
    /// Flat color and controls painted over the base glass, before the next refraction.
    pub underlay: Canvas,
    /// Optional second optical pass over painted controls, e.g. a thumb over a rail.
    pub accents: Scene,
    pub ink: Canvas,
    pub backdrop: u32,
    /// Additional passes above `accents` and `ink`, in insertion order.
    pub layers: Vec<OpticalLayer>,
}
impl Drawing {
    pub fn new(size: Size, scale: f32, backdrop: u32) -> Self {
        Self {
            size,
            scale,
            scene: Scene::new(),
            underlay: Canvas::default(),
            accents: Scene::new(),
            ink: Canvas::default(),
            backdrop,
            layers: Vec::new(),
        }
    }
    /// Set preferences before painting. Repaint on a change, as previously
    /// recorded text and vector commands keep their original colours.
    pub fn set_appearance(&mut self, appearance: Appearance) {
        self.scene.set_appearance(appearance);
        self.underlay.set_appearance(appearance);
        self.accents.set_appearance(appearance);
        self.ink.set_appearance(appearance);
        for layer in &mut self.layers {
            layer.scene.set_appearance(appearance);
            layer.ink.set_appearance(appearance);
        }
    }

    pub fn appearance(&self) -> Appearance {
        self.scene.appearance()
    }

    /// Start a new optical plane. Adjacent ink-only planes are batched together.
    pub fn push_layer(&mut self) -> &mut OpticalLayer {
        let mut layer = OpticalLayer::default();
        layer.scene.set_appearance(self.appearance());
        layer.ink.set_appearance(self.appearance());
        self.layers.push(layer);
        self.layers.last_mut().unwrap()
    }

    pub fn is_layered(&self) -> bool {
        !self.accents.is_empty() || self.layers.iter().any(|l| !l.scene.is_empty())
    }

    fn planes(&self) -> impl Iterator<Item = (&Scene, &Canvas)> + Clone {
        [(&self.scene, &self.underlay), (&self.accents, &self.ink)]
            .into_iter()
            .chain(self.layers.iter().map(|l| (&l.scene, &l.ink)))
    }
    /// Scene geometry is already resolved. Kept for consumers of the 0.1 drawing API.
    pub fn finish(self) -> Self {
        self
    }
}

pub struct Capture {
    output: ImageTarget,
}
impl Capture {
    pub fn new(gpu: &Gpu, size: Size) -> Self {
        Self {
            output: texture(
                &gpu.device,
                size,
                RGBA,
                TextureUsages::RENDER_ATTACHMENT
                    | TextureUsages::COPY_SRC
                    | TextureUsages::COPY_DST,
            ),
        }
    }
    pub fn target(&self) -> &TextureView {
        &self.output.view
    }
    /// Copy the most recent frame to CPU memory. Use outside interactive rendering.
    pub fn read(&self, gpu: &Gpu) -> io::Result<image::RgbaImage> {
        let tex = &self.output.texture;
        let row = (4 * tex.width()).next_multiple_of(256);
        let staging = gpu.device.create_buffer(&BufferDescriptor {
            label: None,
            size: row as u64 * tex.height() as u64,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            tex.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &staging,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            tex.size(),
        );
        gpu.queue.submit([encoder.finish()]);
        staging.map_async(MapMode::Read, .., |_| {});
        gpu.wait();
        let bytes = staging.get_mapped_range(..).map_err(io::Error::other)?;
        let mut data = Vec::with_capacity((4 * tex.width() * tex.height()) as usize);
        for line in bytes.chunks_exact(row as usize) {
            data.extend_from_slice(&line[..tex.width() as usize * 4]);
        }
        image::RgbaImage::from_raw(tex.width(), tex.height(), data)
            .ok_or_else(|| io::Error::other("Incomplete GPU readback"))
    }
    pub fn save(&self, gpu: &Gpu, path: impl AsRef<Path>) -> io::Result<()> {
        self.read(gpu)?
            .save_with_format(path, image::ImageFormat::Png)
            .map_err(io::Error::other)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a graphics adapter and Windows fonts"]
    fn foreground_edits_keep_the_prefix_across_consecutive_frames() -> io::Result<()> {
        use crate::optics::{Glass, Rect};
        struct Count(usize);
        impl profiling::Trace for Count {
            fn mark(&mut self, _: &mut CommandEncoder, phase: GpuPhase) {
                self.0 += usize::from(phase == GpuPhase::Ink);
            }
        }
        let gpu = Gpu::new(&instance(), None)?;
        let mut studio = Studio::new(&gpu.device, RGBA);
        let size = (567, 299);
        let out = Capture::new(&gpu, size);
        for depth in [2, 4, 2] {
            studio.release_targets();
            for i in 0..6 {
                let mut frame = Drawing::new(size, 1., 0);
                frame.scene.add(Glass::new(Rect::new(0., 0., 260., 240.)));
                frame.accents.add(Glass::new(Rect::new(85., 65., 82., 82.)));
                let mut ink = &mut frame.ink;
                for j in 2..depth {
                    let layer = frame.push_layer();
                    layer
                        .scene
                        .add(Glass::new(Rect::new(65. * j as f32, 90., 58., 58.)));
                    ink = &mut layer.ink;
                }
                ink.dot(23. + i as f32, 20., 4., Ink(0xffffff, 1.));
                let mut counter = Count(0);
                let mut encoder = gpu.device.create_command_encoder(&Default::default());
                studio.encode_traced(&gpu, &mut encoder, out.target(), &frame, &mut counter);
                gpu.queue.submit([encoder.finish()]);
                assert_eq!(counter.0, if i == 0 { depth } else { 1 }, "frame {i}");
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a graphics adapter and Windows fonts"]
    fn host_fonts_match_the_windows_default() -> io::Result<()> {
        let gpu = Gpu::new(&instance(), None)?;
        let [regular, semibold] = segoe_ui()?;
        let mut frame = Drawing::new((240, 96), 1., 0);
        for (bold, y) in [(false, 24.), (true, 72.)] {
            frame
                .ink
                .text("Glass · Стекло", [12., y], 24., Ink(0xffffff, 1.), bold, 0.);
        }
        let capture = Capture::new(&gpu, frame.size);
        let render = |mut studio: Studio| {
            studio.draw(&gpu, capture.target(), &frame);
            capture.read(&gpu)
        };
        let reference = render(Studio::new(&gpu.device, RGBA))?;
        let swapped = render(Studio::with_fonts(
            &gpu.device,
            RGBA,
            semibold.clone(),
            regular.clone(),
        )?)?;
        assert!(reference != swapped, "the supplied weights were ignored");
        let custom = render(Studio::with_fonts(&gpu.device, RGBA, regular, semibold)?)?;
        assert!(
            reference == custom,
            "host fonts changed the rendered labels"
        );
        Ok(())
    }
}

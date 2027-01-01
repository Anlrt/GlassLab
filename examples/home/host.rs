//! An embedding example with no window or event loop dependency.
//! The application owns the encoder, target, artwork and background pass.
use super::{Graphics, Home, art};
use glass_lab::{
    view::{Backdrop, Compositor, CoverCache, Gpu, OpticalModel, RGBA, Size},
    wgpu::*,
};
use std::{collections::HashMap, io};

#[path = "host_report.rs"]
mod checks;
#[path = "landscape.rs"]
mod landscape;
pub(super) use checks::report;
use landscape::{HEIGHT, WIDTH};

const CAPACITY: usize = 64;
const COVER_BYTES: u64 = WIDTH as u64 * HEIGHT as u64 * 4;
const BUDGET: u64 = CAPACITY as u64 * COVER_BYTES;

/// Revisions live with the model, not the graphics device.
#[derive(Default)]
pub(super) struct Artwork {
    revisions: HashMap<usize, u64>,
    pub(super) wallpaper: u64,
    pending: Option<usize>,
}
impl Artwork {
    pub(super) fn revision(&self, id: usize) -> u64 {
        self.revisions.get(&id).copied().unwrap_or_default()
    }

    pub(super) fn replace(&mut self, id: usize) {
        *self.revisions.entry(id).or_default() += 1;
    }
}

fn texture(gpu: &Gpu, size: Size, usage: TextureUsages, label: &str) -> TextureView {
    gpu.device
        .create_texture(&TextureDescriptor {
            label: Some(label),
            size: Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: RGBA,
            usage: usage | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

struct Library {
    cache: CoverCache,
    uploads: usize,
}

impl Library {
    fn new() -> Self {
        Self {
            cache: CoverCache::new(CAPACITY, BUDGET),
            uploads: 0,
        }
    }

    fn complete(
        &mut self,
        gpu: &Gpu,
        art: &Artwork,
        id: usize,
        revision: u64,
        data: &[u8],
    ) -> io::Result<bool> {
        if art.revision(id) != revision || self.cache.get(id as u64, revision).is_some() {
            return Ok(false);
        }
        let view = texture(gpu, (WIDTH, HEIGHT), TextureUsages::COPY_DST, "Home cover");
        let target = view.texture();
        gpu.queue.write_texture(
            target.as_image_copy(),
            data,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(WIDTH * 4),
                rows_per_image: None,
            },
            target.size(),
        );
        if !self.cache.insert(id as u64, revision, &view) {
            return Err(io::Error::other(
                "Cover outside the configured cache budget",
            ));
        }
        self.uploads += 1;
        Ok(true)
    }

    fn prepare(&mut self, gpu: &Gpu, home: &Home) -> io::Result<()> {
        // Touch all hits before introducing misses. Scrolling backwards
        // through a full cache must not evict the trailing visible band.
        let art = &home.artwork;
        let mut missing = [0; CAPACITY];
        let mut count = 0;
        for (id, _) in home.active().list.visible().take(CAPACITY) {
            if self.cache.get(id as u64, art.revision(id)).is_none() && art.pending != Some(id) {
                missing[count] = id;
                count += 1;
            }
        }
        for &id in &missing[..count] {
            let revision = art.revision(id);
            let pixels = landscape::pixels(id, revision);
            self.complete(gpu, art, id, revision, &pixels)?;
        }
        Ok(())
    }
}

struct Sky {
    pipeline: RenderPipeline,
    image: Option<(Size, TextureView)>,
    palette: Option<u64>,
    revision: u64,
}

impl Sky {
    fn new(device: &Device) -> Self {
        let module = device.create_shader_module(include_wgsl!("sky.wgsl"));
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("Application wallpaper"),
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
        Self {
            pipeline,
            image: None,
            palette: None,
            revision: 0,
        }
    }

    fn record(
        &mut self,
        gpu: &Gpu,
        encoder: &mut CommandEncoder,
        size: Size,
        palette: u64,
    ) -> Backdrop<'_> {
        if self.image.as_ref().is_none_or(|(s, _)| *s != size) {
            self.image = Some((
                size,
                texture(
                    gpu,
                    size,
                    TextureUsages::RENDER_ATTACHMENT,
                    "Application backdrop",
                ),
            ));
            self.palette = None;
        }
        let (_, view) = self.image.as_ref().unwrap();
        if self.palette != Some(palette) {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                color_attachments: &[Some(RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color::BLACK),
                        store: StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            let first = (palette & 1) as u32;
            pass.draw(0..3, first..first + 1);
            self.palette = Some(palette);
            self.revision += 1;
        }
        Backdrop::versioned(view, self.revision)
    }
}

/// Throw away this entire object and the last drawing on device recreation.
pub(super) struct Host {
    compositor: Compositor,
    sky: Sky,
    library: Library,
}

impl Host {
    pub(super) fn new(gpu: &Gpu, format: TextureFormat, graphics: Graphics) -> io::Result<Self> {
        let mut compositor = Compositor::new(&gpu.device, format)?;
        compositor.set_backdrop_scale(graphics.scale);
        compositor.set_optical_model(OpticalModel::Projected);
        Ok(Self {
            compositor,
            sky: Sky::new(&gpu.device),
            library: Library::new(),
        })
    }

    fn encode(
        &mut self,
        gpu: &Gpu,
        home: &mut Home,
        target: &TextureView,
    ) -> io::Result<CommandBuffer> {
        self.library.prepare(gpu, home)?;
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let background = self
            .sky
            .record(gpu, &mut encoder, home.size, home.artwork.wallpaper);
        let drawing = home.draw_with(Some(&self.library.cache));
        self.compositor
            .encode(&gpu.queue, &mut encoder, background, target, drawing)
            .map_err(io::Error::other)?;
        Ok(encoder.finish())
    }

    fn discard(&mut self) {
        // Neither the host pass nor derived backdrop textures reached the GPU.
        self.sky.palette = None;
        self.compositor.release_targets();
    }

    pub(super) fn render(
        &mut self,
        gpu: &Gpu,
        home: &mut Home,
        target: &TextureView,
    ) -> io::Result<()> {
        let frame = self
            .encode(gpu, home, target)
            .inspect_err(|_| self.discard())?;
        gpu.queue.submit([frame]);
        Ok(())
    }
}

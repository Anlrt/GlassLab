//! Small renderer shared by the standalone lab and offscreen integration tests.
//! No window, controller or event loop is created here.
mod frost;
mod ink;
mod native;
use crate::optics::Scene;
pub use ink::{Canvas, Ink};
pub use native::{Frame, Renderer};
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
            request(optional).or_else(|_| request(Features::empty()))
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
    renderer: Renderer,
    overlay: Option<(ImageTarget, Renderer)>,
    ink: ink::Brush,
    backdrop: Option<ImageTarget>,
    retained: bool,
    paper: RenderPipeline,
    params: Buffer,
    group: BindGroup,
    cache: Option<u32>,
    pending_photo: Option<image::RgbaImage>,
    has_photo: bool,
}
impl Studio {
    pub fn new(device: &Device, format: TextureFormat) -> Self {
        assert!(format.is_srgb());
        let code = concat!(include_str!("wall.wgsl"), "\n", include_str!("paper.wgsl"));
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
        Self {
            ink: ink::Brush::new(device, format),
            renderer: Renderer::new(device, format),
            overlay: None,
            backdrop: None,
            retained: false,
            paper,
            params,
            group,
            cache: None,
            pending_photo: None,
            has_photo: false,
        }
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
    /// Free the optional intermediate texture and its dependent GPU resources.
    /// A later frame with accents recreates them on demand.
    pub fn release_overlay(&mut self) {
        self.overlay = None;
        self.retained = false;
    }
    /// Release all resolution-dependent targets. Keep the imported photo,
    /// font atlas and pipelines so a visible frame can be rebuilt on demand.
    pub fn release_targets(&mut self) {
        self.release_overlay();
        self.renderer.release_targets();
        self.backdrop = None;
        self.cache = None;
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
            self.cache = Some(key);
        }
        let overlay = if frame.accents.is_empty() {
            // Tab and the lightweight mode may suppress accents for just a
            // frame. Keep one scratch target and its bindings for reuse.
            None
        } else {
            let (base, top) = self.overlay.get_or_insert_with(|| {
                (
                    texture(
                        device,
                        size,
                        self.renderer.format,
                        TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                    ),
                    self.renderer.clear_layer(device),
                )
            });
            Some((&base.view, top))
        };
        let base_target = overlay.as_ref().map_or(target, |(view, _)| *view);
        let surface = Frame {
            content: &backdrop.view,
            target: base_target,
            size,
            scale: frame.scale,
            content_changed: dirty,
        };
        let (below, above, same_below) = self.ink.prepare(
            device,
            queue,
            size,
            frame.scale,
            &frame.underlay,
            &frame.ink,
        );
        let retain = self.retained && overlay.is_some() && same_below;
        self.retained = overlay.is_some();
        if let Some((content, renderer)) = overlay {
            let base_changed = if let Some(mut pass) =
                self.renderer
                    .encode(device, queue, encoder, &surface, &frame.scene, retain)
            {
                self.ink.paint(&mut pass, below);
                true
            } else {
                false
            };
            let mut pass = renderer
                .encode(
                    device,
                    queue,
                    encoder,
                    &Frame {
                        content,
                        target,
                        size,
                        scale: frame.scale,
                        content_changed: base_changed,
                    },
                    &frame.accents,
                    false,
                )
                .expect("the final target is always redrawn");
            self.ink.paint(&mut pass, above);
        } else {
            let mut pass = self
                .renderer
                .encode(device, queue, encoder, &surface, &frame.scene, false)
                .expect("the final target is always redrawn");
            self.ink.paint(&mut pass, below.start..above.end);
        }
    }
}
/// One immutable snapshot of a simulated scene, plus a native-resolution foreground.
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
        }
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
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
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

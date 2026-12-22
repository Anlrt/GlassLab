//! Small renderer shared by the standalone lab and offscreen integration tests.
//! No window, controller or event loop is created here.
mod ink;
use crate::optics::{Frame, Renderer, Scene};
pub use ink::{Canvas, Ink};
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
        let (device, queue) =
            pollster::block_on(adapter.request_device(&DeviceDescriptor::default()))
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
    ink: ink::Brush,
    backdrop: ImageTarget,
    paper: RenderPipeline,
    params: Buffer,
    group: BindGroup,
    cache: Option<u32>,
    photo: Option<image::RgbaImage>,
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
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &paper.get_bind_group_layout(0),
            entries: &[BindGroupEntry {
                binding: 0,
                resource: params.as_entire_binding(),
            }],
        });
        Self {
            ink: ink::Brush::new(device, format),
            renderer: Renderer::new(device, format),
            backdrop: Self::blank(device, (1, 1)),
            paper,
            params,
            group,
            cache: None,
            photo: None,
        }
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
        self.photo = Some(reader.decode()?.into_rgba8());
        self.cache = None;
        Ok(())
    }
    pub fn draw(&mut self, gpu: &Gpu, target: &TextureView, frame: &Drawing) {
        let Gpu { device, queue, .. } = gpu;
        let size = frame.size;
        let mut encoder = device.create_command_encoder(&Default::default());
        let key = frame.backdrop;
        if self.backdrop.texture.width() != size.0 || self.backdrop.texture.height() != size.1 {
            self.backdrop = Self::blank(device, size);
            self.cache = None;
        }
        let dirty = self.cache != Some(key);
        if dirty {
            if let Some(photo) = self.photo.as_ref().filter(|_| key == 3) {
                let scaled = image::DynamicImage::ImageRgba8(photo.clone()).resize_to_fill(
                    size.0,
                    size.1,
                    image::imageops::FilterType::Triangle,
                );
                queue.write_texture(
                    self.backdrop.texture.as_image_copy(),
                    scaled.as_bytes(),
                    TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(4 * size.0),
                        rows_per_image: None,
                    },
                    self.backdrop.texture.size(),
                );
            } else {
                queue.write_buffer(
                    &self.params,
                    0,
                    bytemuck::cast_slice(&[size.0 as f32, size.1 as f32, key as f32, 0.]),
                );
                let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                    label: Some("Static background"),
                    color_attachments: &[Some(attachment(
                        &self.backdrop.view,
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
            }
            self.cache = Some(key);
        }
        self.renderer.render(
            device,
            queue,
            &mut encoder,
            &Frame {
                content: &self.backdrop.view,
                target,
                size,
                scale: frame.scale,
                content_changed: dirty,
            },
            &frame.scene,
        );
        self.ink
            .paint(queue, &mut encoder, target, size, frame.scale, &frame.ink);
        queue.submit([encoder.finish()]);
    }
}
/// One immutable snapshot of a simulated scene, plus a native-resolution foreground.
pub struct Drawing {
    pub size: Size,
    pub scale: f32,
    pub scene: Scene,
    pub ink: Canvas,
    pub backdrop: u32,
}
impl Drawing {
    pub fn new(size: Size, scale: f32, backdrop: u32) -> Self {
        let mut scene = Scene::new();
        scene.appearance.dark = true;
        scene.appearance.adapt_to_content = false;
        scene.physics = false;
        Self {
            size,
            scale,
            scene,
            ink: Canvas::default(),
            backdrop,
        }
    }
    /// The caller animates the geometry. Settle the engine's initial materialisation.
    pub fn finish(mut self) -> Self {
        self.scene.update(0.);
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
    pub fn save(&self, gpu: &Gpu, path: impl AsRef<Path>) -> io::Result<()> {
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
        image::save_buffer_with_format(
            path,
            &data,
            tex.width(),
            tex.height(),
            image::ColorType::Rgba8,
            image::ImageFormat::Png,
        )
        .map_err(io::Error::other)
    }
}

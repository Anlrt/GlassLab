//! Glass Lab rasterizer. One background instance and one cropped quad per optical
//! layer. The optical field of a fused cluster is evaluated only within its bounds.
use super::{Ink, Size, attachment, frost::Frost};
use crate::optics::{Scene, Vec2};
use bytemuck::{Pod, Zeroable};
use wgpu::*;

pub struct Frame<'a> {
    /// Sharp, filterable texture, with exactly the dimensions of the target.
    pub content: &'a TextureView,
    pub target: &'a TextureView,
    pub size: Size,
    pub scale: f32,
    /// Set when pixels in an existing content view have changed.
    pub content_changed: bool,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct SurfaceData {
    bounds: [f32; 4],
    optics: [f32; 4],
    tint: [f32; 4],
    lighting: [f32; 4],
    shade: [f32; 4],
    parts: [u32; 4],
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Part {
    rect: [f32; 4],
    corner: [f32; 4],
    flow: [f32; 4],
}

#[derive(Default)]
struct Batch {
    surfaces: Vec<SurfaceData>,
    parts: Vec<Part>,
}
impl Batch {
    fn prepare(&mut self, scene: &Scene, scale: f32, size: Size) {
        self.surfaces.clear();
        self.parts.clear();
        let limit = Vec2::new(size.0 as f32, size.1 as f32);
        let source = scene.light_degrees.to_radians();
        let (sin, cos) = source.sin_cos();
        for layer in scene.layers() {
            let first = self.parts.len();
            let mut min = Vec2::splat(f32::INFINITY);
            let mut max = -min;
            let mut smallest = f32::INFINITY;
            for glass in &layer.parts {
                let r = glass.rect;
                let half = Vec2::new(r.width, r.height) * (0.5 * scale);
                let center = r.center() * scale;
                let radius = glass.corner_radius() * scale;
                let (shift, across) = glass.flow_map();
                let shift = shift * scale;
                let across = across / scale;
                let [a, b, d] = glass.stretch_matrix();
                // |t| <= 1 on the contour, hence |t² - 1/4| <= 3/4.
                let swept = half + shift.abs() * 0.75;
                let extent = Vec2::new(
                    a * swept.x + b.abs() * swept.y,
                    b.abs() * swept.x + d * swept.y,
                );
                min = min.min(center - extent);
                max = max.max(center + extent);
                smallest = smallest.min(half.min_element());
                self.parts.push(Part {
                    rect: [center.x, center.y, half.x, half.y],
                    corner: [radius, d, -b, a],
                    flow: [shift.x, shift.y, across.x, across.y],
                });
            }
            // Do not inflate a group while its smallest member is appearing.
            let join = (layer.spacing * scale).min(smallest * 0.85);
            let m = layer.parts[0].material;
            let sh = m.shadow;
            let blur = (sh.blur * scale).max(0.5);
            let dy = sh.offset_y * scale;
            let margin = 2. + blur * 3. + dy.abs() + join;
            min = (min - margin).max(Vec2::ZERO);
            max = (max + margin).min(limit);
            if min.x >= max.x || min.y >= max.y {
                self.parts.truncate(first);
                continue;
            }
            self.surfaces.push(SurfaceData {
                bounds: [min.x, min.y, max.x, max.y],
                optics: [
                    m.refraction.clamp(0., 1.),
                    (m.depth * scale).max(0.),
                    m.frost * scale,
                    m.dispersion.clamp(0., 1.),
                ],
                tint: m.tint.map_or([0.; 4], |c| Ink(c.rgb, c.alpha).linear()),
                lighting: [cos, sin, m.specular.clamp(0., 1.), m.dim.clamp(0., 1.)],
                shade: [dy, blur, sh.opacity.clamp(0., 1.), join],
                parts: [first as u32, layer.parts.len() as u32, 0, 0],
            });
        }
    }
}

struct Bindings {
    source: TextureView,
    blurred: TextureView,
    group: BindGroup,
}

pub struct Renderer {
    pub(super) format: TextureFormat,
    pipeline: RenderPipeline,
    sampler: Sampler,
    frost: Option<Frost>,
    is_overlay: bool,
    viewport: Buffer,
    surfaces: Buffer,
    parts: Buffer,
    bindings: Option<Bindings>,
    batch: Batch,
}

fn storage(device: &Device, name: &'static str, size: u64) -> Buffer {
    device.create_buffer(&BufferDescriptor {
        label: Some(name),
        size,
        usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

impl Renderer {
    pub fn new(device: &Device, format: TextureFormat) -> Self {
        let module = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Glass Lab optics"),
            source: ShaderSource::Wgsl(include_str!("native.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("Glass Lab surface composition"),
            layout: None,
            vertex: VertexState {
                module: &module,
                entry_point: Some("placement"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            fragment: Some(FragmentState {
                module: &module,
                entry_point: Some("optics"),
                compilation_options: Default::default(),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
            }),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&SamplerDescriptor {
            label: Some("Frost interpolation"),
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            mipmap_filter: MipmapFilterMode::Linear,
            ..Default::default()
        });
        Self::with_resources(device, format, pipeline, sampler, Some(Frost::new(device)))
    }

    // The top layer starts with clear controls. Reuse compiled shader state,
    // but allocate its own instance buffers for submission in the same frame.
    pub(super) fn clear_layer(&self, device: &Device) -> Self {
        Self::with_resources(
            device,
            self.format,
            self.pipeline.clone(),
            self.sampler.clone(),
            None,
        )
    }

    fn with_resources(
        device: &Device,
        format: TextureFormat,
        pipeline: RenderPipeline,
        sampler: Sampler,
        frost: Option<Frost>,
    ) -> Self {
        let viewport = device.create_buffer(&BufferDescriptor {
            label: Some("Glass Lab viewport"),
            size: 16,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            format,
            pipeline,
            sampler,
            viewport,
            is_overlay: frost.is_none(),
            frost,
            surfaces: storage(device, "Glass layers", 4096),
            parts: storage(device, "Glass contours", 4096),
            batch: Batch::default(),
            bindings: None,
        }
    }

    /// Encode a frame. Submit commands before using this renderer for another frame.
    pub fn render(
        &mut self,
        device: &Device,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        frame: &Frame<'_>,
        scene: &Scene,
    ) {
        let scale = frame.scale.max(0.001);
        self.batch.prepare(scene, scale, frame.size);
        let sharp = self.is_overlay && self.batch.surfaces.iter().all(|s| s.optics[2] <= 0.);
        let blurred = if sharp {
            frame.content
        } else {
            self.frost
                .get_or_insert_with(|| Frost::new(device))
                .prepare(
                    device,
                    encoder,
                    frame.content,
                    frame.size,
                    frame.content_changed,
                )
        };
        let viewport = [
            frame.size.0 as f32,
            frame.size.1 as f32,
            scale,
            sharp as u8 as f32,
        ];
        queue.write_buffer(&self.viewport, 0, bytemuck::cast_slice(&viewport));
        for (buffer, bytes, label) in [
            (
                &mut self.surfaces,
                bytemuck::cast_slice::<_, u8>(&self.batch.surfaces),
                "Glass layers",
            ),
            (
                &mut self.parts,
                bytemuck::cast_slice(&self.batch.parts),
                "Glass contours",
            ),
        ] {
            if bytes.len() as u64 > buffer.size() {
                *buffer = storage(device, label, bytes.len().next_power_of_two() as u64);
                self.bindings = None;
            }
            if !bytes.is_empty() {
                queue.write_buffer(buffer, 0, bytes);
            }
        }
        if self
            .bindings
            .as_ref()
            .is_none_or(|b| &b.source != frame.content || &b.blurred != blurred)
        {
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: Some("Glass Lab light and geometry"),
                layout: &self.pipeline.get_bind_group_layout(0),
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: self.viewport.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: self.surfaces.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: self.parts.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 3,
                        resource: BindingResource::TextureView(frame.content),
                    },
                    BindGroupEntry {
                        binding: 4,
                        resource: BindingResource::TextureView(blurred),
                    },
                    BindGroupEntry {
                        binding: 5,
                        resource: BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            self.bindings = Some(Bindings {
                source: frame.content.clone(),
                blurred: blurred.clone(),
                group,
            });
        }
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("Glass Lab composite"),
            color_attachments: &[Some(attachment(frame.target, LoadOp::Clear(Color::BLACK)))],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bindings.as_ref().unwrap().group, &[]);
        pass.draw(0..4, 0..1 + self.batch.surfaces.len() as u32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::optics::{Glass, Rect};
    #[test]
    fn culling_preserves_indices_and_respects_scale() {
        let mut s = Scene::new();
        s.add(Glass::new(Rect::new(2000., 0., 20., 20.)));
        let id = s.add_container(10., 0);
        for x in [30., 70.] {
            s.add(Glass::new(Rect::new(x, 0., 20., 20.)).container(id));
        }
        let mut batch = Batch::default();
        batch.prepare(&s, 2., (320, 180));
        assert_eq!(batch.parts.len(), 2);
        assert_eq!(batch.surfaces.len(), 1);
        assert_eq!(batch.surfaces[0].parts[..2], [0, 2]);
        assert_eq!(batch.parts[1].rect, [160., 20., 20., 20.]);
        batch.prepare(&Scene::new(), 1., (320, 180));
        assert!(batch.surfaces.is_empty() && batch.parts.is_empty());
    }
}

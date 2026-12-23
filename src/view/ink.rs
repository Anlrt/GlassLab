use super::{ImageTarget, attachment, texture};
use crate::optics::{Rect, Vec2};
use ab_glyph::{Font, FontArc, PxScale, ScaleFont, point};
use std::collections::HashMap;
use wgpu::*;

const ATLAS: u32 = 2048;
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Quad {
    rect: [f32; 4],
    tint: [f32; 4],
    atlas: [f32; 4],
    param: [f32; 4],
}
#[derive(Clone, Copy)]
struct Glyph {
    uv: [f32; 4],
    pos: [f32; 4],
}
#[derive(Clone, Copy)]
pub struct Ink(pub u32, pub f32);
impl Ink {
    pub(super) fn linear(self) -> [f32; 4] {
        let at = |s: u32| {
            let v = ((self.0 >> s) & 255) as f32 / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        [at(16), at(8), at(0), self.1]
    }
}
enum Item {
    Thumb(Rect, Ink),
    Stroke(Rect, f32, f32, f32, Ink),
    Label(String, Vec2, f32, Ink, bool, f32, f32, f32),
}
/// Front layer. Coordinates are logical points. Alignment runs from 0 (left) to 1 (right).
#[derive(Default)]
pub struct Canvas(Vec<Item>);
impl Canvas {
    pub fn fill(&mut self, rect: Rect, r: f32, c: Ink) {
        self.0.push(Item::Stroke(rect, r, 0., 0., c));
    }
    pub fn thumb(&mut self, rect: Rect, c: Ink) {
        self.0.push(Item::Thumb(rect, c));
    }
    pub fn outline(&mut self, rect: Rect, r: f32, width: f32, c: Ink) {
        self.0.push(Item::Stroke(rect, r, width, 0., c));
    }
    pub fn dot(&mut self, x: f32, y: f32, r: f32, c: Ink) {
        self.fill(Rect::new(x - r, y - r, 2. * r, 2. * r), r, c);
    }
    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], w: f32, c: Ink) {
        let (a, b) = (Vec2::from(a), Vec2::from(b));
        let v = b - a;
        self.0.push(Item::Stroke(
            Rect::centered((a + b) * 0.5, Vec2::new(v.length() + w, w)),
            w * 0.5,
            0.,
            v.y.atan2(v.x),
            c,
        ));
    }
    pub fn text(&mut self, s: &str, at: [f32; 2], size: f32, c: Ink, bold: bool, align: f32) {
        self.0.push(Item::Label(
            s.into(),
            at.into(),
            size,
            c,
            bold,
            align,
            1.,
            0.,
        ));
    }
    /// Scale one pre-rasterised label as a surface unfolds. Bend follows the spring velocity.
    pub fn reveal_text(&mut self, s: &str, at: [f32; 2], size: f32, c: Ink, scale: f32, bend: f32) {
        self.0.push(Item::Label(
            s.into(),
            at.into(),
            size,
            c,
            true,
            0.,
            scale,
            bend,
        ));
    }
}

pub(super) struct Brush {
    fonts: [FontArc; 2],
    atlas: ImageTarget,
    cache: HashMap<(char, u32, bool), Glyph>,
    pen: [u32; 3],
    instances: Vec<Quad>,
    buffer: Buffer,
    viewport: Buffer,
    pipeline: RenderPipeline,
    group: BindGroup,
}
impl Brush {
    pub fn new(device: &Device, fmt: TextureFormat) -> Self {
        let dir = std::env::var_os("WINDIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| "C:/Windows".into())
            .join("Fonts");
        let load = |name| {
            FontArc::try_from_vec(std::fs::read(dir.join(name)).expect("Segoe UI font unavailable"))
                .expect("invalid font")
        };
        let fonts = [load("segoeui.ttf"), load("seguisb.ttf")];
        let module = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Glass Lab ink"),
            source: ShaderSource::Wgsl(include_str!("ink.wgsl").into()),
        });
        let pipeline=device.create_render_pipeline(&RenderPipelineDescriptor{
            label:Some("Labels and vector ink"),layout:None,
            vertex:VertexState{module:&module,entry_point:Some("vertex"),compilation_options:Default::default(),buffers:&[Some(VertexBufferLayout{
                array_stride:64,step_mode:VertexStepMode::Instance,attributes:&vertex_attr_array![0=>Float32x4,1=>Float32x4,2=>Float32x4,3=>Float32x4]
            })]},
            primitive:PrimitiveState{topology:PrimitiveTopology::TriangleStrip,..Default::default()},
            fragment:Some(FragmentState{module:&module,entry_point:Some("fragment"),compilation_options:Default::default(),
                targets:&[Some(ColorTargetState{format:fmt,blend:Some(BlendState::ALPHA_BLENDING),write_mask:ColorWrites::ALL})]}),
            depth_stencil:None,multisample:Default::default(),multiview_mask:None,cache:None
        });
        let atlas = texture(
            device,
            (ATLAS, ATLAS),
            TextureFormat::R8Unorm,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        );
        let sampler = device.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        let alloc = |size, usage| {
            device.create_buffer(&BufferDescriptor {
                label: None,
                size,
                usage: usage | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let buffer = alloc(64 * 1024, BufferUsages::VERTEX);
        let viewport = alloc(16, BufferUsages::UNIFORM);
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&atlas.view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&sampler),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: viewport.as_entire_binding(),
                },
            ],
        });
        Self {
            fonts,
            pipeline,
            atlas,
            group,
            buffer,
            viewport,
            cache: Default::default(),
            pen: [0; 3],
            instances: Vec::new(),
        }
    }
    fn label(&mut self, queue: &Queue, item: &Item, scale: f32) {
        let Item::Label(text, at, size, color, bold, align, zoom, bend) = item else {
            return;
        };
        let px = (size * scale).round().clamp(7., 180.) as u32;
        let font = &self.fonts[*bold as usize];
        let f = font.as_scaled(
            font.pt_to_px_scale(px as f32 * 0.75)
                .unwrap_or(PxScale::from(px as f32)),
        );
        let width = text
            .chars()
            .map(|ch| f.h_advance(f.glyph_id(ch)))
            .sum::<f32>();
        let mut x = -align * width;
        let y = (f.ascent() + f.descent()) * 0.5 - px as f32 * 0.04;
        let origin = *at * scale;
        let ink = color.linear();
        for ch in text.chars() {
            let id = f.glyph_id(ch);
            let advance = f.h_advance(id);
            let old = x;
            x += advance;
            if ch == ' ' {
                continue;
            }
            let key = (ch, px, *bold);
            let g = if let Some(g) = self.cache.get(&key) {
                *g
            } else {
                let Some(outline) =
                    font.outline_glyph(id.with_scale_and_position(f.scale(), point(0., 0.)))
                else {
                    continue;
                };
                let bounds = outline.px_bounds();
                let w = bounds.width() as u32;
                let h = bounds.height() as u32;
                if w * h == 0 {
                    continue;
                }
                let [mut left, mut top, mut line] = self.pen;
                if left + w + 2 >= ATLAS {
                    left = 0;
                    top += line;
                    line = 0;
                }
                if top + h + 2 >= ATLAS {
                    continue;
                }
                let mut pixels = vec![0u8; ((w + 2) * (h + 2)) as usize];
                outline.draw(|u, v, c| {
                    pixels[((v + 1) * (w + 2) + u + 1) as usize] = (c * 255.).round() as u8
                });
                queue.write_texture(
                    TexelCopyTextureInfo {
                        origin: Origin3d {
                            x: left,
                            y: top,
                            z: 0,
                        },
                        ..self.atlas.texture.as_image_copy()
                    },
                    &pixels,
                    TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(w + 2),
                        rows_per_image: None,
                    },
                    Extent3d {
                        width: w + 2,
                        height: h + 2,
                        depth_or_array_layers: 1,
                    },
                );
                self.pen = [left + w + 2, top, line.max(h + 2)];
                let g = Glyph {
                    uv: [left + 1, top + 1, w, h].map(|n| n as f32 / ATLAS as f32),
                    pos: [bounds.min.x, bounds.min.y, w as f32, h as f32],
                };
                self.cache.insert(key, g);
                g
            };
            let [dx, dy, w, h] = g.pos;
            let phase = (old / width.max(0.001) + align) * std::f32::consts::PI;
            let deform = bend * phase.sin();
            let top = (y + dy) * zoom + deform * px as f32;
            let left = (old + dx) * zoom;
            let pos = origin + Vec2::new(left, top);
            let p = if *zoom == 1. && *bend == 0. {
                pos.round()
            } else {
                pos
            };
            self.instances.push(Quad {
                rect: [p.x + w * zoom / 2., p.y + h * zoom / 2., w * zoom, h * zoom],
                tint: ink,
                atlas: g.uv,
                param: [0., 0., bend * phase.cos() * 0.22, 1.],
            });
        }
    }
    fn append(&mut self, queue: &Queue, k: f32, canvas: &Canvas) {
        for item in &canvas.0 {
            match item {
                Item::Thumb(r, color) => {
                    let p = r.center() * k;
                    self.instances.push(Quad {
                        rect: [p.x, p.y, r.width * k, r.height * k],
                        tint: color.linear(),
                        atlas: [0.; 4],
                        param: [0., 0., 0., 2.],
                    });
                }
                Item::Stroke(r, radius, w, angle, color) => {
                    let p = r.center() * k;
                    let radius = radius.min(r.width.min(r.height) * 0.5);
                    self.instances.push(Quad {
                        rect: [p.x, p.y, r.width * k, r.height * k],
                        tint: color.linear(),
                        atlas: [0.; 4],
                        param: [k * radius, k * w, *angle, 0.],
                    });
                }
                _ => self.label(queue, item, k),
            }
        }
    }
    pub fn prepare(
        &mut self,
        device: &Device,
        queue: &Queue,
        layout: (u32, u32),
        k: f32,
        below: &Canvas,
        above: &Canvas,
    ) -> (std::ops::Range<u32>, std::ops::Range<u32>) {
        self.instances.clear();
        if self.pen[1] > ATLAS - 500 {
            self.cache.clear();
            self.pen = [0; 3];
        }
        self.append(queue, k, below);
        let split = self.instances.len() as u32;
        self.append(queue, k, above);
        if self.instances.is_empty() {
            return (0..0, 0..0);
        }
        let bytes = bytemuck::cast_slice::<Quad, u8>(&self.instances);
        if bytes.len() as u64 > self.buffer.size() {
            self.buffer = device.create_buffer(&BufferDescriptor {
                label: Some("Glass Lab ink instances"),
                size: (bytes.len() as u64).next_power_of_two(),
                usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        queue.write_buffer(
            &self.viewport,
            0,
            bytemuck::cast_slice(&[layout.0 as f32, layout.1 as f32, 0., 0.]),
        );
        queue.write_buffer(&self.buffer, 0, bytes);
        (0..split, split..self.instances.len() as u32)
    }
    pub fn paint(
        &self,
        encoder: &mut CommandEncoder,
        output: &TextureView,
        range: std::ops::Range<u32>,
    ) {
        if range.is_empty() {
            return;
        }
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("Foreground"),
            color_attachments: &[Some(attachment(output, LoadOp::Load))],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(0..4, range);
    }
}

use super::{ImageTarget, texture};
use crate::optics::{Rect, Vec2};
use ab_glyph::{Font, FontArc, PxScale, ScaleFont, point};
use std::collections::HashMap;
use std::io;
use std::sync::{Arc, LazyLock};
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
    advance: f32,
}
#[derive(Clone, Copy)]
pub struct Ink(pub u32, pub f32);
impl Ink {
    pub(super) fn linear(self) -> [f32; 4] {
        static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
            std::array::from_fn(|i| {
                let v = i as f32 / 255.;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            })
        });
        let table = &*LINEAR;
        let at = |s: u32| table[((self.0 >> s) & 255) as usize];
        [at(16), at(8), at(0), self.1]
    }
}
#[derive(Clone, PartialEq)]
enum Item {
    Thumb(Rect, [f32; 4]),
    Stroke(Rect, f32, f32, f32, [f32; 4]),
    Label(Arc<str>, Vec2, f32, [f32; 4], bool, f32, f32, f32),
}
/// Front layer. Coordinates are logical points. Alignment runs from 0 (left) to 1 (right).
#[derive(Default)]
pub struct Canvas(Vec<Item>);
impl Canvas {
    pub fn fill(&mut self, rect: Rect, r: f32, c: Ink) {
        self.0.push(Item::Stroke(rect, r, 0., 0., c.linear()));
    }
    pub fn thumb(&mut self, rect: Rect, c: Ink) {
        self.0.push(Item::Thumb(rect, c.linear()));
    }
    pub fn outline(&mut self, rect: Rect, r: f32, width: f32, c: Ink) {
        self.0.push(Item::Stroke(rect, r, width, 0., c.linear()));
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
            c.linear(),
        ));
    }
    pub fn text(&mut self, s: &str, at: [f32; 2], size: f32, c: Ink, bold: bool, align: f32) {
        self.0.push(Item::Label(
            s.into(),
            at.into(),
            size,
            c.linear(),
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
            c.linear(),
            true,
            0.,
            scale,
            bend,
        ));
    }
}

// All planes share the same atlas and a single upload. Writing a separate list
// to the same buffer for every pass would overwrite earlier draws on submission.
#[derive(Default)]
struct List {
    items: Vec<Item>,
    range: std::ops::Range<u32>,
    unchanged: bool,
}
#[derive(Default)]
struct Prepared {
    layout: Option<(u32, u32)>,
    scale: f32,
    lists: Vec<List>,
}

pub(super) struct Brush {
    fonts: [FontArc; 2],
    atlas: ImageTarget,
    cache: HashMap<(char, u32, bool), Glyph>,
    pen: [u32; 3],
    instances: Vec<Quad>,
    prepared: Prepared,
    buffer: Buffer,
    viewport: Buffer,
    pipeline: RenderPipeline,
    group: BindGroup,
}
fn parse_font(bytes: Vec<u8>, weight: &str) -> io::Result<FontArc> {
    match FontArc::try_from_vec(bytes) {
        Ok(font) if font.height_unscaled() > 0. => Ok(font),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Invalid {weight} font"),
        )),
    }
}

impl Brush {
    pub fn new(
        device: &Device,
        fmt: TextureFormat,
        regular: Vec<u8>,
        semibold: Vec<u8>,
    ) -> io::Result<Self> {
        let fonts = [
            parse_font(regular, "regular")?,
            parse_font(semibold, "semibold")?,
        ];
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
        Ok(Self {
            fonts,
            pipeline,
            atlas,
            group,
            buffer,
            viewport,
            cache: Default::default(),
            pen: [0; 3],
            instances: Vec::new(),
            prepared: Prepared::default(),
        })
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
        let width = if *align == 0. && *bend == 0. {
            0.
        } else {
            text.chars()
                .map(|ch| {
                    self.cache
                        .get(&(ch, px, *bold))
                        .map_or_else(|| f.h_advance(f.glyph_id(ch)), |g| g.advance)
                })
                .sum::<f32>()
        };
        let mut x = -align * width;
        let y = (f.ascent() + f.descent()) * 0.5 - px as f32 * 0.04;
        let origin = *at * scale;
        for ch in text.chars() {
            let old = x;
            let key = (ch, px, *bold);
            let g = if let Some(g) = self.cache.get(&key) {
                x += g.advance;
                *g
            } else {
                let id = f.glyph_id(ch);
                let advance = f.h_advance(id);
                x += advance;
                if ch == ' ' {
                    continue;
                }
                let Some(outline) =
                    font.outline_glyph(id.with_scale_and_position(f.scale(), point(0., 0.)))
                else {
                    continue;
                };
                let bounds = outline.px_bounds();
                let w = bounds.width() as u32;
                let h = bounds.height() as u32;
                // A custom font can have glyphs much wider than its em square.
                if w == 0 || h == 0 || w > ATLAS - 2 || h > ATLAS - 2 {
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
                    advance,
                };
                self.cache.insert(key, g);
                g
            };
            let [dx, dy, w, h] = g.pos;
            let (deform, angle) = if *bend == 0. {
                (0., 0.)
            } else {
                let phase = (old / width.max(0.001) + align) * std::f32::consts::PI;
                (bend * phase.sin(), bend * phase.cos() * 0.22)
            };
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
                tint: *color,
                atlas: g.uv,
                param: [0., 0., angle, 1.],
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
                        tint: *color,
                        atlas: [0.; 4],
                        param: [0., 0., 0., 2.],
                    });
                }
                Item::Stroke(r, radius, w, angle, color) => {
                    let p = r.center() * k;
                    let radius = radius.min(r.width.min(r.height) * 0.5);
                    self.instances.push(Quad {
                        rect: [p.x, p.y, r.width * k, r.height * k],
                        tint: *color,
                        atlas: [0.; 4],
                        param: [k * radius, k * w, *angle, 0.],
                    });
                }
                _ => self.label(queue, item, k),
            }
        }
    }
    pub fn prepare(&mut self, device: &Device, queue: &Queue, frame: &super::Drawing) {
        let layout = frame.size;
        let k = frame.scale;
        if self.pen[1] > ATLAS - 500 {
            self.cache.clear();
            self.pen = [0; 3];
            self.prepared.layout = None;
        }
        let count = 2 + frame.layers.len();
        let same = self.prepared.layout == Some(layout) && self.prepared.scale == k;
        let mut dirty = self.prepared.lists.len() != count;
        self.prepared.lists.resize_with(count, List::default);
        for (list, (_, canvas)) in self.prepared.lists.iter_mut().zip(frame.planes()) {
            list.unchanged = same && list.items == canvas.0;
            dirty |= !list.unchanged;
        }
        if !dirty {
            return;
        }
        self.instances.clear();
        for (i, (_, canvas)) in frame.planes().enumerate() {
            let start = self.instances.len() as u32;
            self.append(queue, k, canvas);
            let list = &mut self.prepared.lists[i];
            list.range = start..self.instances.len() as u32;
            if !list.unchanged {
                list.items.clone_from(&canvas.0);
            }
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
        if self.prepared.layout != Some(layout) {
            queue.write_buffer(
                &self.viewport,
                0,
                bytemuck::cast_slice(&[layout.0 as f32, layout.1 as f32, 0., 0.]),
            );
        }
        if !bytes.is_empty() {
            queue.write_buffer(&self.buffer, 0, bytes);
        }
        self.prepared.layout = Some(layout);
        self.prepared.scale = k;
    }

    pub fn list(&self, index: usize) -> (std::ops::Range<u32>, bool) {
        let list = &self.prepared.lists[index];
        (list.range.clone(), list.unchanged)
    }

    // Include rotated lines, bent glyphs and the antialias fringe in ink.wgsl.
    pub fn extend_bounds(&self, range: std::ops::Range<u32>, bounds: &mut super::stack::Bounds) {
        for q in &self.instances[range.start as usize..range.end as usize] {
            let [x, y, w, h] = q.rect;
            let half = Vec2::new(w.abs(), h.abs()) * 0.5 + 1.5;
            let extent = if q.param[2] == 0. {
                half
            } else {
                let (s, c) = q.param[2].sin_cos();
                half * c.abs() + Vec2::new(half.y, half.x) * s.abs()
            };
            bounds.include(Vec2::new(x, y) - extent, Vec2::new(x, y) + extent);
        }
    }

    pub fn paint(&self, pass: &mut RenderPass<'_>, range: std::ops::Range<u32>) {
        if range.is_empty() {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(0..4, range);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_fonts_report_the_weight_without_a_device() {
        for (data, weight) in [
            (Vec::new(), "regular"),
            (b"not a font".to_vec(), "semibold"),
        ] {
            let err = parse_font(data, weight).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidData);
            assert!(err.to_string().contains(weight));
        }
    }
}

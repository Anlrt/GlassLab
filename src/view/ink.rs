use super::{Cover, ImageTarget, TextMetrics, native::Part, texture};
use crate::optics::{Appearance, Glass, Rect, Shape, Vec2};
use ab_glyph::{Font, ScaleFont, point};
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
#[repr(C)]
#[derive(Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Mask {
    part: Part,
    tint: [f32; 4],
    // Half-open bounds in logical coordinates. Sharing the tint index keeps
    // the quad format and draw count independent of the number of viewports.
    clip: [f32; 4],
}
const UNBOUNDED: [f32; 4] = [f32::MIN, f32::MIN, f32::MAX, f32::MAX];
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
#[derive(Clone, Copy, PartialEq)]
struct LabelMotion {
    zoom: f32,
    bend: f32,
    softness: f32,
}
impl LabelMotion {
    const STILL: Self = Self {
        zoom: 1.,
        bend: 0.,
        softness: 0.,
    };

    // Ease back onto the pixel grid during the last part of the transition.
    // Rounding only the final frame can move a glyph by half a pixel at once.
    fn alignment(self) -> f32 {
        let motion = ((self.zoom - 1.).abs() * 32.)
            .max(self.bend.abs() * 24.)
            .max(self.softness * 8.)
            .min(1.);
        1. - motion * motion * (3. - 2. * motion)
    }

    // Filter radius in atlas UV and extra coverage on each side in screen
    // pixels. Linear interpolation adds half a texel to the filter support.
    fn filter(self, px: u32) -> (f32, f32) {
        if self.softness == 0. {
            return (0., 0.);
        }
        let radius = (px as f32 * 0.065).clamp(0.7, 1.85) * self.softness;
        (radius / ATLAS as f32, (radius + 0.5) * self.zoom)
    }
}
#[derive(Clone, PartialEq)]
enum Item {
    Mask(u32),
    Cover(Rect, f32, [f32; 4], f32),
    Thumb(Rect, [f32; 4]),
    Stroke(Rect, Shape, f32, f32, [f32; 4]),
    Label(Arc<str>, Vec2, f32, [f32; 4], bool, f32, LabelMotion),
}
/// Front layer. Coordinates are logical points. Alignment runs from 0 (left) to 1 (right).
#[derive(Default)]
pub struct Canvas {
    appearance: Appearance,
    items: Vec<Item>,
    // Keep view identity out of the geometry comparison. A new revision
    // with the same crop never invalidates the glyphs in this list.
    covers: Vec<Cover>,
    masks: Vec<Mask>,
    current_mask: u32,
}
impl Canvas {
    /// Preferences for controls and custom foreground ink painted from now on.
    pub fn set_appearance(&mut self, appearance: Appearance) {
        self.appearance = appearance;
    }

    pub fn appearance(&self) -> Appearance {
        self.appearance
    }

    pub(super) fn reset(&mut self) {
        self.items.clear();
        self.covers.clear();
        self.masks.clear();
        self.current_mask = 0;
    }

    fn active_mask(&self) -> Mask {
        if self.current_mask == 0 {
            Mask {
                part: bytemuck::Zeroable::zeroed(),
                tint: [0.; 4],
                clip: UNBOUNDED,
            }
        } else {
            self.masks[self.current_mask as usize - 1]
        }
    }

    fn masked(&mut self, mask: Mask, draw: impl FnOnce(&mut Self)) {
        let parent = self.current_mask;
        let start = self.items.len();
        self.masks.push(mask);
        self.current_mask = self.masks.len() as u32;
        self.items.push(Item::Mask(self.current_mask));
        draw(self);
        self.current_mask = parent;
        if self.items.len() == start + 1 {
            self.items.pop();
            self.masks.pop();
        } else {
            self.items.push(Item::Mask(parent));
        }
    }

    /// Constrain ink to a local viewport without changing the drawing origin.
    /// Nested viewports intersect. Pixel centers on the right or bottom edge
    /// are excluded. The callback runs once even if the intersection is empty.
    /// This affects only ink, including glyphs, lines and [Self::tint_through].
    /// Use [crate::routing::Space::clipped] separately for pointer targets.
    pub fn clipped(&mut self, rect: Rect, draw: impl FnOnce(&mut Self)) {
        let mut mask = self.active_mask();
        let [left, top, right, bottom] = mask.clip;
        let x = left.max(rect.x);
        let y = top.max(rect.y);
        let r = right.min(rect.x + rect.width);
        let b = bottom.min(rect.y + rect.height);
        if !rect.center().is_finite() || x >= r || y >= b {
            draw(&mut Self {
                appearance: self.appearance,
                ..Self::default()
            });
            return;
        }
        mask.clip = [x, y, r, b];
        self.masked(mask, draw);
    }

    /// Recolor the portion of the enclosed ink covered by one glass contour.
    /// The tint's alpha is the blend strength. Glyph and stroke coverage stay
    /// intact. Place this ink below the lens to refract the tinted contents.
    /// Nested calls temporarily replace the enclosing tint and retain its clip.
    pub fn tint_through(&mut self, lens: &Glass, tint: Ink, draw: impl FnOnce(&mut Self)) {
        let mask = Mask {
            part: Part::new(lens, 1.),
            tint: tint.linear(),
            clip: self.active_mask().clip,
        };
        self.masked(mask, draw);
    }

    pub(super) fn local(&mut self, origin: Vec2, paint: impl FnOnce(&mut Self)) -> bool {
        let start = self.items.len();
        let first = self.masks.len();
        paint(self);
        if origin != Vec2::ZERO {
            for mask in &mut self.masks[first..] {
                mask.part.rect[0] += origin.x;
                mask.part.rect[1] += origin.y;
                if mask.clip != UNBOUNDED {
                    for xy in mask.clip.as_chunks_mut::<2>().0 {
                        xy[0] += origin.x;
                        xy[1] += origin.y;
                    }
                }
            }
            for item in self.items.iter_mut().skip(start) {
                match item {
                    Item::Mask(_) => {}
                    Item::Stroke(r, ..) | Item::Thumb(r, ..) | Item::Cover(r, ..) => {
                        r.x += origin.x;
                        r.y += origin.y;
                    }
                    Item::Label(_, p, ..) => *p += origin,
                }
            }
        }
        self.items.len() > start
    }

    pub fn fill(&mut self, rect: Rect, r: f32, c: Ink) {
        self.fill_shape(rect, Shape::Rounded(r), c);
    }

    /// Center-crop a [Cover] to fill a rounded rectangle. Clipping and
    /// tinting follow the same rules as [Self::fill]. Radius is in logical
    /// points and opacity in 0..=1. Retains the view until this canvas resets.
    pub fn cover(&mut self, rect: Rect, radius: f32, cover: &Cover, opacity: f32) {
        if !rect.center().is_finite()
            || rect.width <= 0.
            || rect.height <= 0.
            || !opacity.is_finite()
            || opacity <= 0.
            || !radius.is_finite()
        {
            return;
        }
        let (w, h) = cover.size();
        let ratio = (rect.width / rect.height) * (h as f32 / w as f32);
        let u = ratio.min(1.);
        let v = ratio.recip().min(1.);
        let crop = [(1. - u) * 0.5, (1. - v) * 0.5, u, v];
        let r = radius.clamp(0., rect.width.min(rect.height) * 0.5);
        self.items.push(Item::Cover(rect, r, crop, opacity.min(1.)));
        self.covers.push(cover.clone());
    }

    pub(super) fn aliases(&self, texture: &Texture) -> bool {
        self.covers.iter().any(|c| c.view.texture() == texture)
    }
    /// Flat ink with the same rest contour as a glass surface.
    pub fn fill_shape(&mut self, rect: Rect, shape: Shape, c: Ink) {
        self.items
            .push(Item::Stroke(rect, shape, 0., 0., c.linear()));
    }
    pub fn thumb(&mut self, rect: Rect, c: Ink) {
        self.items.push(Item::Thumb(rect, c.linear()));
    }
    pub fn outline(&mut self, rect: Rect, r: f32, width: f32, c: Ink) {
        self.outline_shape(rect, Shape::Rounded(r), width, c);
    }
    /// Place the stroke inside the supplied contour, in logical points.
    pub fn outline_shape(&mut self, rect: Rect, shape: Shape, width: f32, c: Ink) {
        self.items
            .push(Item::Stroke(rect, shape, width, 0., c.linear()));
    }
    pub fn dot(&mut self, x: f32, y: f32, r: f32, c: Ink) {
        self.fill(Rect::new(x - r, y - r, 2. * r, 2. * r), r, c);
    }
    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], w: f32, c: Ink) {
        let (a, b) = (Vec2::from(a), Vec2::from(b));
        let v = b - a;
        self.items.push(Item::Stroke(
            Rect::centered((a + b) * 0.5, Vec2::new(v.length() + w, w)),
            Shape::Capsule,
            0.,
            v.y.atan2(v.x),
            c.linear(),
        ));
    }
    pub fn text(&mut self, s: &str, at: [f32; 2], size: f32, c: Ink, bold: bool, align: f32) {
        self.items.push(Item::Label(
            s.into(),
            at.into(),
            size,
            c.linear(),
            bold,
            align,
            LabelMotion::STILL,
        ));
    }
    /// Scale one pre-rasterised label as a surface unfolds. Bend follows the spring velocity.
    pub fn reveal_text(&mut self, s: &str, at: [f32; 2], size: f32, c: Ink, scale: f32, bend: f32) {
        self.morph_text(s, at, size, c, scale, bend, 0.);
    }
    /// Scale and curve a semibold label, with temporary defocus in 0..=1.
    /// Animate `scale` to 1 and both `bend` and `softness` to zero to recover
    /// the exact pixel-aligned label. The glyph atlas uses only the rest size.
    #[allow(clippy::too_many_arguments)]
    pub fn morph_text(
        &mut self,
        s: &str,
        at: [f32; 2],
        size: f32,
        c: Ink,
        scale: f32,
        bend: f32,
        softness: f32,
    ) {
        if !scale.is_finite() || scale <= 0. || !bend.is_finite() {
            return;
        }
        self.items.push(Item::Label(
            s.into(),
            at.into(),
            size,
            c.linear(),
            true,
            0.,
            LabelMotion {
                zoom: scale,
                bend,
                softness: if softness.is_finite() {
                    softness.clamp(0., 1.)
                } else {
                    0.
                },
            },
        ));
    }
}

// All planes share the same atlas and a single upload. Writing a separate list
// to the same buffer for every pass would overwrite earlier draws on submission.
#[derive(Default)]
struct List {
    items: Vec<Item>,
    covers: Vec<Cover>,
    cover_slots: Vec<usize>,
    mask_start: usize,
    range: std::ops::Range<u32>,
    unchanged: bool,
    damage: Option<[u32; 4]>,
}
#[derive(Default)]
struct Prepared {
    layout: Option<(u32, u32)>,
    scale: f32,
    lists: Vec<List>,
    scratch: Vec<Quad>,
    masks: Vec<Mask>,
}

// Keep the packed CPU buffer in draw order. Only a change in the number of
// instances shifts subsequent planes. Compare bits, not floating-point values.
fn patch_plane(
    packed: &mut Vec<Quad>,
    range: std::ops::Range<usize>,
    incoming: &[Quad],
) -> std::ops::Range<usize> {
    let start = range.start;
    let old = bytemuck::cast_slice::<Quad, [u8; size_of::<Quad>()]>(&packed[range.clone()]);
    let new = bytemuck::cast_slice::<Quad, [u8; size_of::<Quad>()]>(incoming);
    let common = old.len().min(new.len());
    let first = old
        .iter()
        .zip(new)
        .position(|(a, b)| a != b)
        .unwrap_or(common);
    if old.len() != new.len() {
        packed.splice(start + first..range.end, incoming[first..].iter().copied());
        return start + first..packed.len();
    }
    if first == common {
        return start..start;
    }
    let end = old.iter().zip(new).rposition(|(a, b)| a != b).unwrap() + 1;
    let changed = start + first..start + end;
    packed[changed.clone()].copy_from_slice(&incoming[first..end]);
    changed
}

pub(super) struct Brush {
    pub(super) fonts: TextMetrics,
    atlas: ImageTarget,
    cache: HashMap<(char, u32, bool), Glyph>,
    pen: [u32; 3],
    instances: Vec<Quad>,
    prepared: Prepared,
    buffer: Buffer,
    viewport: Buffer,
    pipeline: RenderPipeline,
    group: BindGroup,
    sampler: Sampler,
    bindings: HashMap<TextureView, (BindGroup, bool)>,
    cover_draws: Vec<(u32, BindGroup)>,
    masks: Vec<Mask>,
    mask_buffer: Buffer,
    mask_group: BindGroup,
}

fn image_group(
    device: &Device,
    pipeline: &RenderPipeline,
    view: &TextureView,
    sampler: &Sampler,
    viewport: &Buffer,
) -> BindGroup {
    device.create_bind_group(&BindGroupDescriptor {
        label: Some("Ink image"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(view),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::Sampler(sampler),
            },
            BindGroupEntry {
                binding: 2,
                resource: viewport.as_entire_binding(),
            },
        ],
    })
}

fn mask_storage(device: &Device, pipeline: &RenderPipeline, capacity: u64) -> (Buffer, BindGroup) {
    let buffer = device.create_buffer(&BufferDescriptor {
        label: Some("Ink contours"),
        size: capacity,
        usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let group = device.create_bind_group(&BindGroupDescriptor {
        label: Some("Ink contours"),
        layout: &pipeline.get_bind_group_layout(1),
        entries: &[BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        }],
    });
    (buffer, group)
}
impl Brush {
    pub fn new(
        device: &Device,
        fmt: TextureFormat,
        regular: Vec<u8>,
        semibold: Vec<u8>,
    ) -> io::Result<Self> {
        let fonts = TextMetrics::with_fonts(regular, semibold)?;
        let module = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Glass Lab ink"),
            source: ShaderSource::Wgsl(
                concat!(include_str!("contour.wgsl"), "\n", include_str!("ink.wgsl")).into(),
            ),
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
        let (mask_buffer, mask_group) = mask_storage(device, &pipeline, 1024);
        let group = image_group(device, &pipeline, &atlas.view, &sampler, &viewport);
        Ok(Self {
            fonts,
            pipeline,
            atlas,
            group,
            sampler,
            bindings: HashMap::new(),
            cover_draws: Vec::new(),
            masks: Vec::new(),
            mask_buffer,
            mask_group,
            buffer,
            viewport,
            cache: Default::default(),
            pen: [0; 3],
            instances: Vec::new(),
            prepared: Prepared::default(),
        })
    }
    fn label(&mut self, queue: &Queue, item: &Item, scale: f32) {
        let Item::Label(text, at, size, color, bold, align, motion) = item else {
            return;
        };
        let (px, f) = self.fonts.scaled(*size, *bold, scale);
        let LabelMotion { zoom, bend, .. } = *motion;
        let align_strength = motion.alignment();
        let (radius, margin) = motion.filter(px);
        let width = if *align == 0. && bend == 0. {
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
                let Some(outline) = f
                    .font
                    .outline_glyph(id.with_scale_and_position(f.scale(), point(0., 0.)))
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
            let (deform, angle) = if bend == 0. {
                (0., 0.)
            } else {
                let phase = (old / width.max(0.001) + align) * std::f32::consts::PI;
                (bend * phase.sin(), bend * phase.cos() * 0.22)
            };
            let top = (y + dy) * zoom + deform * px as f32;
            let left = (old + dx) * zoom;
            let pos = origin + Vec2::new(left, top);
            let p = if align_strength == 1. {
                pos.round()
            } else if align_strength > 0. {
                pos.lerp(pos.round(), align_strength)
            } else {
                pos
            };
            self.instances.push(Quad {
                rect: [p.x + w * zoom / 2., p.y + h * zoom / 2., w * zoom, h * zoom],
                tint: *color,
                atlas: g.uv,
                param: [radius, margin, angle, 1.],
            });
        }
    }
    fn append(&mut self, queue: &Queue, k: f32, canvas: &Canvas, mask_start: usize, plane: usize) {
        let mut tag = 0.;
        self.prepared.lists[plane].cover_slots.clear();
        for item in &canvas.items {
            let first = self.instances.len();
            match item {
                Item::Mask(id) => {
                    // The low two bits of the instance kind select stroke,
                    // glyph, thumb or cover. No extra vertex data for unmasked ink.
                    tag = if *id == 0 {
                        0.
                    } else {
                        4. * (mask_start as u32 + id) as f32
                    };
                    continue;
                }
                Item::Cover(r, radius, crop, opacity) => {
                    self.prepared.lists[plane].cover_slots.push(first);
                    let p = r.center() * k;
                    self.instances.push(Quad {
                        rect: [p.x, p.y, r.width * k, r.height * k],
                        tint: [1., 1., 1., *opacity],
                        atlas: *crop,
                        param: [radius * k, 0., 0., 3.],
                    });
                }
                Item::Thumb(r, color) => {
                    let p = r.center() * k;
                    self.instances.push(Quad {
                        rect: [p.x, p.y, r.width * k, r.height * k],
                        tint: *color,
                        atlas: [0.; 4],
                        param: [0., 0., 0., 2.],
                    });
                }
                Item::Stroke(r, shape, w, angle, color) => {
                    let p = r.center() * k;
                    let half = Vec2::new(r.width, r.height) * 0.5;
                    let (radius, curve) = shape.contour(half).gpu(k);
                    self.instances.push(Quad {
                        rect: [p.x, p.y, r.width * k, r.height * k],
                        tint: *color,
                        // Only glyphs and covers need UVs. Reuse these lanes for
                        // the curve without changing the vertex stride.
                        atlas: curve,
                        param: [radius, k * w, *angle, 0.],
                    });
                }
                _ => self.label(queue, item, k),
            }
            if tag != 0. {
                for q in &mut self.instances[first..] {
                    q.param[3] += tag;
                }
            }
        }
    }
    // Keep exactly the visible views. Bindings survive a reorder or an
    // in-place update, but scrolling away releases the renderer's handles.
    fn bind_covers(&mut self, device: &Device) {
        self.cover_draws.clear();
        for list in &self.prepared.lists {
            debug_assert_eq!(list.covers.len(), list.cover_slots.len());
            for (cover, &slot) in list.covers.iter().zip(&list.cover_slots) {
                let (group, used) = self.bindings.entry(cover.view.clone()).or_insert_with(|| {
                    (
                        image_group(
                            device,
                            &self.pipeline,
                            &cover.view,
                            &self.sampler,
                            &self.viewport,
                        ),
                        false,
                    )
                });
                *used = true;
                self.cover_draws
                    .push((list.range.start + slot as u32, group.clone()));
            }
        }
        self.bindings.retain(|_, (_, used)| std::mem::take(used));
    }

    pub(super) fn release_covers(&mut self) {
        if !self.cover_draws.is_empty() {
            self.cover_draws.clear();
            self.bindings.clear();
            for list in &mut self.prepared.lists {
                list.covers.clear();
                list.cover_slots.clear();
            }
            self.prepared.layout = None;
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
        let mut rebind = count < self.prepared.lists.len() && !self.cover_draws.is_empty();
        if count < self.prepared.lists.len() {
            self.instances
                .truncate(self.prepared.lists[count].range.start as usize);
        }
        self.prepared.lists.resize_with(count, List::default);
        self.masks.clear();
        let mut dirty = self.instances.len()..0;
        let mut start = 0;
        for (i, (_, canvas)) in frame.planes().enumerate() {
            let list = &mut self.prepared.lists[i];
            let end = start + list.range.len();
            let mask_start = self.masks.len();
            self.masks.extend_from_slice(&canvas.masks);
            let reuse_quads = same && list.mask_start == mask_start && list.items == canvas.items;
            let covers_changed = list.covers != canvas.covers;
            rebind |= covers_changed
                || (!canvas.covers.is_empty()
                    && (!reuse_quads || list.range.start != start as u32));
            list.damage = None;
            // Moving a lens or clip requires repainting its plane, but neither a
            // second glyph run nor a new upload of stationary instances.
            let same_masks = self.prepared.masks.get(mask_start..self.masks.len())
                == Some(canvas.masks.as_slice());
            let retained = same && i > 0 && i + 1 < count;
            list.unchanged = reuse_quads && same_masks && !covers_changed;
            if covers_changed {
                if retained && reuse_quads && same_masks {
                    let mut bounds = super::stack::Bounds::empty();
                    for ((old, new), &slot) in list
                        .covers
                        .iter()
                        .zip(&canvas.covers)
                        .zip(&list.cover_slots)
                    {
                        if old != new {
                            Self::include_quads(
                                std::slice::from_ref(&self.instances[start + slot]),
                                &mut bounds,
                            );
                        }
                    }
                    list.damage = bounds.pixels(layout);
                }
                list.covers.clone_from(&canvas.covers);
            }
            if reuse_quads {
                list.range = start as u32..end as u32;
                start = end;
                continue;
            }
            list.items.clone_from(&canvas.items);
            list.mask_start = mask_start;
            // Generate just this plane. Reuse the staging allocation across
            // planes and frames without copying stationary glyphs.
            std::mem::swap(&mut self.instances, &mut self.prepared.scratch);
            self.instances.clear();
            self.append(queue, k, canvas, mask_start, i);
            std::mem::swap(&mut self.instances, &mut self.prepared.scratch);
            // Only a retained middle layer can repaint part of its ink.
            // Masks move independently of their quads, so fall back for them.
            if retained && !covers_changed && canvas.masks.is_empty() {
                self.prepared.lists[i].damage = Self::changed_pixels(
                    &self.instances[start..end],
                    &self.prepared.scratch,
                    layout,
                );
            }
            let changed = patch_plane(&mut self.instances, start..end, &self.prepared.scratch);
            if !changed.is_empty() {
                dirty.start = dirty.start.min(changed.start);
                dirty.end = dirty.end.max(changed.end);
            }
            let next = start + self.prepared.scratch.len();
            self.prepared.lists[i].range = start as u32..next as u32;
            start = next;
        }
        if rebind {
            self.bind_covers(device);
        }
        // A later splice may have shortened the dirty tail. Removed quads
        // need no write because they are outside every draw range.
        dirty.end = dirty.end.min(self.instances.len());
        if self.masks != self.prepared.masks {
            let bytes = bytemuck::cast_slice(&self.masks);
            if bytes.len() as u64 > self.mask_buffer.size() {
                (self.mask_buffer, self.mask_group) = mask_storage(
                    device,
                    &self.pipeline,
                    bytes.len().next_power_of_two() as u64,
                );
            }
            if !bytes.is_empty() {
                queue.write_buffer(&self.mask_buffer, 0, bytes);
            }
            std::mem::swap(&mut self.masks, &mut self.prepared.masks);
        }
        if dirty.is_empty() && same {
            return;
        }
        let bytes = (self.instances.len() * size_of::<Quad>()) as u64;
        if bytes > self.buffer.size() {
            self.buffer = device.create_buffer(&BufferDescriptor {
                label: Some("Glass Lab ink instances"),
                size: bytes.next_power_of_two(),
                usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            dirty = 0..self.instances.len();
        }
        if !same {
            queue.write_buffer(
                &self.viewport,
                0,
                bytemuck::cast_slice(&[layout.0 as f32, layout.1 as f32, k, 0.]),
            );
        }
        if !dirty.is_empty() {
            queue.write_buffer(
                &self.buffer,
                (dirty.start * size_of::<Quad>()) as u64,
                bytemuck::cast_slice(&self.instances[dirty]),
            );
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
        Self::include_quads(
            &self.instances[range.start as usize..range.end as usize],
            bounds,
        );
    }

    pub fn damage(&self, index: usize) -> Option<[u32; 4]> {
        self.prepared.lists[index].damage
    }

    fn changed_pixels(old: &[Quad], new: &[Quad], size: super::Size) -> Option<[u32; 4]> {
        if old.len() != new.len() {
            return None;
        }
        let mut bounds = super::stack::Bounds::empty();
        for (before, after) in old.iter().zip(new) {
            if bytemuck::bytes_of(before) != bytemuck::bytes_of(after) {
                Self::include_quads(&[*before, *after], &mut bounds);
            }
        }
        bounds.pixels(size)
    }

    fn include_quads(quads: &[Quad], bounds: &mut super::stack::Bounds) {
        for q in quads {
            let [x, y, w, h] = q.rect;
            let fringe = if q.param[3] as u32 & 3 == 1 {
                q.param[1].max(1.5)
            } else {
                1.5
            };
            let half = Vec2::new(w.abs(), h.abs()) * 0.5 + fringe;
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
        pass.set_bind_group(1, &self.mask_group, &[]);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        // Preserve painter order even when adjacent ink planes were batched.
        // Ordinary ink still submits a single draw with the glyph atlas.
        let mut start = range.start;
        let first = self.cover_draws.partition_point(|(slot, _)| *slot < start);
        for (slot, group) in &self.cover_draws[first..] {
            if *slot >= range.end {
                break;
            }
            if start < *slot {
                pass.set_bind_group(0, &self.group, &[]);
                pass.draw(0..4, start..*slot);
            }
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..4, *slot..*slot + 1);
            start = *slot + 1;
        }
        if start < range.end {
            pass.set_bind_group(0, &self.group, &[]);
            pass.draw(0..4, start..range.end);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(x: f32) -> Quad {
        Quad {
            rect: [x, 0., 1., 1.],
            tint: [1.; 4],
            atlas: [0.; 4],
            param: [0.; 4],
        }
    }

    #[test]
    fn ink_upload_skips_identical_instances_at_both_ends() {
        let mut packed = [1., 2., 0., 4., 5.].map(quad).to_vec();
        let plane = [2., -0., 4.].map(quad);
        assert_eq!(patch_plane(&mut packed, 1..4, &plane), 2..3);
        assert!(packed[2].rect[0].is_sign_negative());
        assert!(patch_plane(&mut packed, 1..4, &plane).is_empty());
    }

    #[test]
    fn resizing_a_plane_keeps_the_following_plane_in_draw_order() {
        let mut packed = [1., 2., 5., 6.].map(quad).to_vec();
        let xs = |quads: &[Quad]| quads.iter().map(|q| q.rect[0]).collect::<Vec<_>>();
        assert_eq!(
            patch_plane(&mut packed, 1..2, &[2., 3., 4.].map(quad)),
            2..6
        );
        assert_eq!(xs(&packed), [1., 2., 3., 4., 5., 6.]);
        assert_eq!(patch_plane(&mut packed, 1..4, &[]), 1..3);
        assert_eq!(xs(&packed), [1., 5., 6.]);
        assert!(patch_plane(&mut packed, 1..3, &[]).is_empty());
        assert_eq!(xs(&packed), [1.]);
    }

    #[test]
    fn grouped_tints_follow_the_local_origin_and_restore_the_parent() {
        let mut canvas = Canvas::default();
        let lens = Glass::new(Rect::new(1., 2., 24., 12.));
        let color = Ink(0xffffff, 1.);
        canvas.local(Vec2::new(20., 30.), |c| {
            c.tint_through(&lens, color, |c| {
                c.tint_through(&lens, color, |c| c.dot(6., 6., 3., color));
            });
        });
        assert!(matches!(
            canvas.items.as_slice(),
            [
                Item::Mask(1),
                Item::Mask(2),
                Item::Stroke(..),
                Item::Mask(1),
                Item::Mask(0)
            ]
        ));
        assert!(
            canvas
                .masks
                .iter()
                .all(|mask| mask.part.rect == [33., 38., 12., 6.])
        );
    }

    #[test]
    fn clip_intersects_translates_and_preserves_a_nested_tint() {
        let mut c = Canvas::default();
        let ink = Ink(0xff0000, 1.);
        let lens = Glass::new(Rect::new(0., 0., 20., 12.));
        c.local(Vec2::new(10., 4.), |c| {
            c.clipped(Rect::new(0., 0., 14., 12.), |c| {
                c.tint_through(&lens, ink, |c| {
                    c.clipped(Rect::new(7., -4., 20., 12.), |c| c.dot(10., 8., 4., ink));
                    c.dot(5., 6., 2., ink);
                });
                c.dot(2., 4., 1., ink);
            });
        });
        assert_eq!(c.masks.len(), 3);
        assert_eq!(c.masks[0].clip, [10., 4., 24., 16.]);
        assert_eq!(c.masks[1].clip, c.masks[0].clip);
        assert_eq!(c.masks[2].clip, [17., 4., 24., 12.]);
        assert_eq!(c.masks[2].part.rect, [20., 10., 10., 6.]);
        assert_eq!(c.masks[2].tint, ink.linear());
        assert_eq!(c.current_mask, 0);
        assert!(matches!(
            c.items.as_slice(),
            [
                Item::Mask(1),
                Item::Mask(2),
                Item::Mask(3),
                Item::Stroke(..),
                Item::Mask(2),
                Item::Stroke(..),
                Item::Mask(1),
                Item::Stroke(..),
                Item::Mask(0),
            ]
        ));
    }

    #[test]
    fn empty_clips_execute_without_adding_ink_or_a_pass_boundary() {
        let mut c = Canvas::default();
        let mut calls = 0;
        let used = c.local(Vec2::ZERO, |c| {
            c.clipped(Rect::new(0., 0., 14., 12.), |c| {
                for x in [14., 20., f32::NAN] {
                    c.clipped(Rect::new(x, 0., 5., 5.), |c| {
                        calls += 1;
                        c.dot(1., 1., 1., Ink(0, 1.));
                    });
                }
            });
        });
        assert_eq!(calls, 3);
        assert!(!used && c.masks.is_empty());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires a graphics adapter and Windows fonts"]
    fn moving_clip_invalidates_retained_text_and_strokes() -> io::Result<()> {
        use crate::view::{Capture, Composition, Gpu, RGBA, Studio, instance};
        let gpu = Gpu::new(&instance(), None)?;
        let mut studio = Studio::new(&gpu.device, RGBA);
        let size = (315, 145);
        let out = Capture::new(&gpu, size);
        let scale = 1.5;
        let offset = Vec2::new(10., 5.);
        let mut frame = Composition::new(size, scale);
        // Only the clip changes. All glyph and stroke instances are cached.
        for x in [20., 70., 20.] {
            frame.reset(size, scale);
            let mut group = frame.root();
            group.content(|c| c.fill(Rect::new(0., 0., 210., 100.), 0., Ink(0, 1.)));
            group.group(offset, |g| {
                g.content(|c| {
                    let white = Ink(0xffffff, 1.);
                    c.clipped(Rect::new(x, 10., 35., 70.), |c| {
                        c.text("WWWWWW", [0., 30.], 28., white, true, 0.);
                        c.line([0., 65.], [140., 65.], 6., white);
                    });
                    c.dot(5., 52., 3., white);
                })
            });
            group.glass(Glass::new(Rect::new(187., 0., 12., 12.)));
            assert_eq!(frame.pass_count(), 2);
            studio.draw(&gpu, out.target(), frame.drawing());
            let image = out.read(&gpu)?;
            let mut glyph_pixels = 0;
            for (u, v, pixel) in image.enumerate_pixels() {
                let p = (Vec2::new(u as f32, v as f32) + 0.5) / scale - offset;
                let inside = (x..x + 35.).contains(&p.x);
                if (0.0..140.).contains(&p.x) && (64.0..66.).contains(&p.y) {
                    assert_eq!(pixel[0] > 128, inside, "wrong stroke at {p:?}");
                }
                if p.x < 140. && (15.0..45.).contains(&p.y) && pixel[0] > 128 {
                    assert!(inside, "glyph escaped at {p:?}");
                    glyph_pixels += 1;
                }
            }
            assert!(glyph_pixels > 50);
            assert!(image.get_pixel(22, 85)[0] > 128, "clip leaked to sibling");
        }
        Ok(())
    }

    #[test]
    fn morph_text_returns_to_the_same_cached_label() {
        let mut c = Canvas::default();
        let ink = Ink(0xffffff, 1.);
        c.text("Glass", [1., 2.], 18., ink, true, 0.);
        for softness in [0., f32::NAN, -1., 0.5, 1., 2.] {
            c.morph_text("Glass", [1., 2.], 18., ink, 1., 0., softness);
        }
        assert!(c.items[1..4].iter().all(|item| item == &c.items[0]));
        assert!(c.items[4] != c.items[0] && c.items[4] != c.items[5]);
        assert!(c.items[5] == c.items[6]);
    }

    #[test]
    fn defocus_covers_the_filter_and_eases_into_pixel_alignment() {
        assert_eq!(LabelMotion::STILL.filter(18), (0., 0.));
        assert_eq!(LabelMotion::STILL.alignment(), 1.);
        for zoom in [0.35, 1., 1.1] {
            let moving = LabelMotion {
                zoom,
                bend: -0.15,
                softness: 1.,
            };
            assert_eq!(moving.alignment(), 0.);
            for px in [7, 18, 36, 180] {
                let (radius, margin) = moving.filter(px);
                let texels = radius * ATLAS as f32;
                assert!((0.7..=1.85).contains(&texels));
                assert_eq!(margin, (texels + 0.5) * zoom);
            }
        }
        let settling = LabelMotion {
            softness: 0.0625,
            ..LabelMotion::STILL
        };
        assert_eq!(settling.alignment(), 0.5);
    }
}

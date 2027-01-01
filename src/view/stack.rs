//! Keep two complete images for small targets. On large displays, render
//! inner glass into a reusable tile while preserving the original UV grid.
use super::{
    Drawing, Frame, ImageTarget, Renderer, Size, frost::Frost, ink::Brush, native::PassKind,
    texture,
};
use crate::optics::Vec2;
use std::ops::Range;
use wgpu::{CommandEncoder, Device, Queue, TextureFormat, TextureUsages, TextureView};

// Round up to avoid reallocating on every step of a resize animation.
fn tile_size(current: Size, area: [u32; 4], canvas: Size) -> Size {
    (
        current.0.max(area[2].next_multiple_of(128)).min(canvas.0),
        current.1.max(area[3].next_multiple_of(128)).min(canvas.1),
    )
}

// Keep headroom through short reversals, but reclaim a large tile if a
// smaller popup remains open. Count frames, so idle scenes need no timer.
fn fit_tile(current: Size, needed: Size, small_frames: &mut u8) -> Size {
    let pixels = |s: Size| u64::from(s.0) * u64::from(s.1);
    if needed.0 <= current.0 && needed.1 <= current.1 && pixels(needed) * 4 < pixels(current) {
        *small_frames += 1;
        if *small_frames == 60 {
            *small_frames = 0;
            return needed;
        }
    } else {
        *small_frames = 0;
    }
    (current.0.max(needed.0), current.1.max(needed.1))
}

pub(super) struct Bounds {
    min: Vec2,
    max: Vec2,
}
impl Bounds {
    pub fn include(&mut self, min: Vec2, max: Vec2) {
        self.min = self.min.min(min);
        self.max = self.max.max(max);
    }

    pub(super) fn empty() -> Self {
        Self {
            min: Vec2::splat(f32::INFINITY),
            max: Vec2::splat(f32::NEG_INFINITY),
        }
    }

    fn glass(stage: &Stage) -> Self {
        let mut b = Self::empty();
        for [x, y, right, bottom] in stage.renderer.surface_bounds() {
            b.include(Vec2::new(x, y), Vec2::new(right, bottom));
        }
        b
    }

    pub(super) fn pixels(self, size: Size) -> Option<[u32; 4]> {
        // Allow one pixel of rasterisation fringe on both sides.
        let [x, y] = (self.min - 1.).as_uvec2().to_array();
        let [right, bottom] = (self.max.ceil() + 1.).as_uvec2().to_array();
        let w = right.min(size.0).saturating_sub(x);
        let h = bottom.min(size.1).saturating_sub(y);
        (w > 0 && h > 0).then_some([x, y, w, h])
    }

    fn patch(stage: &Stage, ink: &Brush, size: Size) -> Option<[u32; 4]> {
        let mut b = Self::glass(stage);
        ink.extend_bounds(stage.ink.clone(), &mut b);
        // Prefer a discard over a large load.
        let area @ [_, _, w, h] = b.pixels(size)?;
        (u64::from(w) * u64::from(h) * 4 < u64::from(size.0) * u64::from(size.1) * 3)
            .then_some(area)
    }
}

type PixelRect = [u32; 4];
const MAX_REGIONS: usize = 8;

/// Absolute pixel coordinates. Keep the original tile projection even when
/// the backdrop and transfer skip the space between distant surfaces.
pub(super) struct Regions {
    pub(super) area: PixelRect,
    rects: [PixelRect; MAX_REGIONS],
    len: usize,
}

fn pixels([_, _, w, h]: PixelRect) -> u64 {
    u64::from(w) * u64::from(h)
}

impl Regions {
    fn plan(area: PixelRect, bounds: impl ExactSizeIterator<Item = [f32; 4]>, size: Size) -> Self {
        // A zero length selects the single dense rectangle. Limit both CPU
        // planning and GPU commands even for adversarial user drawings.
        let mut result = Self {
            area,
            rects: [[0; 4]; MAX_REGIONS],
            len: 0,
        };
        // These are pixel-count heuristics. Neither the sampling resolution
        // nor the scratch texture dimensions depend on which plan wins.
        const MIN_SAVING: u64 = 128 * 1024;
        if pixels(area) < MIN_SAVING || !(2..=32).contains(&bounds.len()) {
            return result;
        }
        for [x, y, right, bottom] in bounds {
            let b = Bounds {
                min: Vec2::new(x, y),
                max: Vec2::new(right, bottom),
            };
            if let Some(rect) = b.pixels(size)
                && !result.insert(rect)
            {
                result.len = 0;
                return result;
            }
        }
        let covered: u64 = result.as_slice().iter().copied().map(pixels).sum();
        if covered + MIN_SAVING > pixels(area) || covered * 10 > pixels(area) * 7 {
            result.len = 0;
        }
        result
    }

    fn insert(&mut self, mut rect: PixelRect) -> bool {
        let mut i = 0;
        while i < self.len {
            let [x, y, w, h] = rect;
            let other @ [u, v, a, b] = self.rects[i];
            let (left, top) = (x.min(u), y.min(v));
            let union = [
                left,
                top,
                (x + w).max(u + a) - left,
                (y + h).max(v + b) - top,
            ];
            let overlaps = x < u + a && u < x + w && y < v + b && v < y + h;
            // Amortize an extra draw and transfer for nearby controls.
            if overlaps || pixels(union) <= (pixels(rect) + pixels(other)) * 115 / 100 + 8192 {
                self.len -= 1;
                self.rects[i] = self.rects[self.len];
                rect = union;
                i = 0; // A larger union can now intersect an earlier rectangle.
            } else {
                i += 1;
            }
        }
        if self.len == MAX_REGIONS {
            return false;
        }
        self.rects[self.len] = rect;
        self.len += 1;
        true
    }

    pub(super) fn as_slice(&self) -> &[PixelRect] {
        if self.len == 0 {
            std::slice::from_ref(&self.area)
        } else {
            &self.rects[..self.len]
        }
    }
}

struct Stage {
    renderer: Renderer,
    planes: Range<usize>,
    ink: Range<u32>,
    ink_same: bool,
    ink_damage: Option<PixelRect>,
    area: [u32; 4],
}
impl Stage {
    fn new(renderer: Renderer) -> Self {
        Self {
            renderer,
            planes: 0..0,
            ink: 0..0,
            ink_same: false,
            ink_damage: None,
            area: [0; 4],
        }
    }
}

pub(super) struct Stack {
    stages: Vec<Stage>,
    ink: Brush,
    upper_frost: Frost,
    canvas: Option<ImageTarget>,
    scratch: Option<ImageTarget>,
    // The compact tile stores the glass before ink. When it covers every
    // previous ink pixel we can restore it instead of rebuilding both layers.
    clean_tile: bool,
    small_frames: u8,
    // Last complete prefix on each image. A local tile never owns one.
    resident: [Option<usize>; 2],
    source: Option<TextureView>,
    size: Size,
}

impl Stack {
    pub(super) fn text_metrics(&self) -> &super::TextMetrics {
        &self.ink.fonts
    }

    pub fn backdrop_scale(&self) -> super::BackdropScale {
        self.upper_frost.scale()
    }

    pub fn set_backdrop_scale(&mut self, scale: super::BackdropScale) {
        if self.backdrop_scale() == scale {
            return;
        }
        // Even identical geometry now samples a different image. Invalidate
        // retained prefixes and release all bind groups pointing at old mips.
        self.resident = [None, None];
        self.upper_frost.set_scale(scale);
        for stage in &mut self.stages {
            stage.renderer.set_backdrop_scale(scale);
        }
    }

    pub fn optical_model(&self) -> super::OpticalModel {
        self.stages[0].renderer.optical_model()
    }

    pub fn set_optical_model(&mut self, model: super::OpticalModel) {
        if self.optical_model() == model {
            return;
        }
        // The retained prefix was shaded with the other model. Even if its
        // geometry is identical, the next frame must rebuild those pixels.
        self.resident = [None, None];
        self.upper_frost.invalidate();
        for stage in &mut self.stages {
            stage.renderer.set_optical_model(model);
        }
    }

    pub fn new(device: &Device, format: TextureFormat, ink: Brush) -> Self {
        let base = Renderer::new(device, format);
        Self {
            upper_frost: base.shared_frost(),
            stages: vec![Stage::new(base)],
            ink,
            canvas: None,
            scratch: None,
            clean_tile: false,
            small_frames: 0,
            resident: [None, None],
            source: None,
            size: (0, 0),
        }
    }

    pub fn release_overlay(&mut self) {
        self.stages.truncate(1);
        self.canvas = None;
        self.scratch = None;
        self.clean_tile = false;
        self.small_frames = 0;
        self.resident = [None, None];
        self.upper_frost.release();
    }

    pub fn release_targets(&mut self) {
        self.release_overlay();
        self.ink.release_covers();
        self.stages[0].renderer.release_targets();
        self.source = None;
    }

    fn prepare(&mut self, device: &Device, queue: &Queue, frame: &Drawing) -> usize {
        self.ink.prepare(device, queue, frame);
        let mut count = 0;
        let mut planes = frame.planes().enumerate().peekable();
        while let Some((start, (scene, _))) = planes.next() {
            if count == self.stages.len() {
                let top = self.stages[0].renderer.clear_layer(device);
                self.stages.push(Stage::new(top));
            }
            let stage = &mut self.stages[count];
            stage.renderer.prepare(scene, frame.scale, frame.size);
            let (mut ink, mut same) = self.ink.list(start);
            let mut end = start + 1;
            // Flat-only planes do not need a new background sample.
            while let Some((index, _)) = planes.next_if(|(_, (scene, _))| scene.is_empty()) {
                let (more, unchanged) = self.ink.list(index);
                ink.end = more.end;
                same &= unchanged;
                end += 1;
            }
            stage.ink_same = same && stage.planes == (start..end);
            stage.ink_damage = if end == start + 1 && stage.planes == (start..end) {
                self.ink.damage(start)
            } else {
                None
            };
            stage.planes = start..end;
            stage.ink = ink;
            count += 1;
        }
        // Keep the small geometry buffers of a nested panel when its popup
        // closes. Unused bind groups must not pin old full-size textures.
        self.stages.truncate(count.max(5));
        for spare in &mut self.stages[count..] {
            spare.renderer.release_targets();
        }
        // A dimmer can move the same glass between the base and upper
        // planes on every open/close. Keep just one pyramid in this case.
        self.stages[0]
            .renderer
            .recycle_frost(&mut self.upper_frost, count == 1);
        // An all-solid stack can let go of its shared pyramid. A single
        // plane retains the short Tab grace period until release_overlay().
        if count >= 2
            && self.stages[1..count]
                .iter()
                .all(|s| s.renderer.max_frost() == 0.)
        {
            self.upper_frost.release();
        }
        // A two-plane scene can stay visible indefinitely after leaving the
        // mixer. Release its scratch image immediately.
        if count == 2 {
            self.scratch = None;
            self.resident[1] = None;
            self.small_frames = 0;
        }
        count
    }

    pub fn encode(
        &mut self,
        device: &Device,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        frame: &Drawing,
        input: Frame<'_>,
        trace: &mut impl super::profiling::Trace,
    ) {
        let size = frame.size;
        if self.size != size {
            self.release_targets();
            self.size = size;
        }
        let changed = input.content_changed || self.source.as_ref() != Some(input.content);
        if changed {
            self.resident = [None, None];
            self.source = Some(input.content.clone());
        }
        let count = self.prepare(device, queue, frame);
        let last = count - 1;
        let format = self.stages[0].renderer.format;
        // At 1080p and below, extra transitions and an ink pass cost more than
        // a second full image in our measurements. Pick once
        // per size. The choice cannot change a material or its sampling.
        let compact = u64::from(size.0) * u64::from(size.1) > 2048 * 1280;
        if last > 0 {
            self.canvas.get_or_insert_with(|| {
                texture(
                    device,
                    size,
                    format,
                    TextureUsages::RENDER_ATTACHMENT
                        | TextureUsages::TEXTURE_BINDING
                        | TextureUsages::COPY_DST,
                )
            });
        }
        let current = self
            .scratch
            .as_ref()
            .map_or((0, 0), |s| (s.texture.width(), s.texture.height()));
        let tile = if compact && last > 1 {
            let mut needed = (0, 0);
            for stage in self.stages.iter_mut().take(last).skip(1) {
                stage.area = Bounds::glass(stage).pixels(size).unwrap_or([0, 0, 1, 1]);
                needed = tile_size(needed, stage.area, size);
            }
            fit_tile(current, needed, &mut self.small_frames)
        } else {
            size
        };
        if last > 1 && tile != current {
            self.clean_tile = false;
            self.scratch = Some(texture(
                device,
                tile,
                format,
                TextureUsages::RENDER_ATTACHMENT
                    | if compact {
                        TextureUsages::COPY_SRC
                    } else {
                        TextureUsages::TEXTURE_BINDING
                    },
            ));
        }

        // Reuse the deepest complete prefix that survived the previous frame.
        // Never skip the final target, which may be a fresh swapchain image.
        let retained = self.resident[0] == Some(0) && self.stages[0].ink_same;
        let prefix = self.stages[..last]
            .iter()
            .take_while(|s| s.ink_same && s.renderer.unchanged())
            .count();
        // Full-size scratch images already contain the previous ink. Redraw
        // its old and new footprints, including the glass beneath them.
        let repaint = if !compact
            && prefix > 0
            && prefix < last
            && self.resident[prefix % 2] == Some(prefix)
            && self.resident[(prefix - 1) % 2] == Some(prefix - 1)
            && self.stages[prefix].renderer.unchanged()
        {
            self.stages[prefix].ink_damage
        } else {
            None
        };
        let restore = compact
            && last == 2
            && self.clean_tile
            && self.resident[0] == Some(1)
            && prefix == 1
            && self.stages[1].renderer.unchanged();
        let mut start = usize::from(restore);
        for slot in &mut self.resident {
            *slot = slot.filter(|&i| i < prefix);
            if let Some(i) = *slot {
                start = start.max(i + 1);
            }
        }

        for i in start..count {
            let inner = compact && i > 0 && i < last;
            let slot = if compact { 0 } else { i % 2 };
            let content = if i == 0 {
                input.content
            } else if !compact && slot == 0 {
                &self.scratch.as_ref().unwrap().view
            } else {
                &self.canvas.as_ref().unwrap().view
            };
            let target = if i == last {
                input.target
            } else if inner || slot == 1 {
                &self.scratch.as_ref().unwrap().view
            } else {
                &self.canvas.as_ref().unwrap().view
            };
            let regions = inner.then(|| {
                let stage = &self.stages[i];
                Regions::plan(stage.area, stage.renderer.surface_bounds(), size)
            });
            let pass_kind = if i == 0 {
                PassKind::Base {
                    retained: retained && last > 0,
                }
            } else {
                // When alternating full images, only the previous stage
                // can differ from the image two passes back.
                let patch = if !compact && i < last && i >= 2 && self.resident[slot] == Some(i - 2)
                {
                    Bounds::patch(&self.stages[i - 1], &self.ink, size)
                } else {
                    None
                };
                PassKind::Upper {
                    frost: &mut self.upper_frost,
                    patch,
                    damage: if i == prefix { repaint } else { None },
                    tile: regions.as_ref().map(|plan| (plan, tile)),
                }
            };
            let surface = Frame {
                content,
                target,
                size,
                scale: frame.scale,
                content_changed: if i == 0 { changed } else { i > start },
            };
            let stage = &mut self.stages[i];
            let rendered = if restore && i == 1 {
                true
            } else if let Some(mut pass) = stage
                .renderer
                .encode(device, queue, encoder, &surface, pass_kind, trace)
            {
                if !inner {
                    self.ink.paint(&mut pass, stage.ink.clone());
                }
                true
            } else {
                false
            };
            if let Some(plan) = regions {
                self.clean_tile = last == 2 && plan.len == 0 && {
                    let mut bounds = Bounds::glass(stage);
                    self.ink.extend_bounds(stage.ink.clone(), &mut bounds);
                    bounds.pixels(size) == Some(plan.area)
                };
                let dirty = stage.ink_damage.filter(|_| restore && self.clean_tile);
                // Commit only the freshly shaded regions. Ink keeps its
                // original projection and may extend well outside this tile.
                let canvas = self.canvas.as_ref().unwrap();
                let copies = if dirty.is_some() {
                    dirty.as_slice()
                } else {
                    plan.as_slice()
                };
                for &[x, y, width, height] in copies {
                    let mut src = self.scratch.as_ref().unwrap().texture.as_image_copy();
                    src.origin = wgpu::Origin3d {
                        x: x - stage.area[0],
                        y: y - stage.area[1],
                        z: 0,
                    };
                    let mut dest = canvas.texture.as_image_copy();
                    dest.origin = wgpu::Origin3d { x, y, z: 0 };
                    encoder.copy_texture_to_texture(
                        src,
                        dest,
                        wgpu::Extent3d {
                            width,
                            height,
                            depth_or_array_layers: 1,
                        },
                    );
                }
                trace.mark(encoder, super::GpuPhase::Copy);
                if !stage.ink.is_empty() {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("Glass Lab inner ink"),
                        color_attachments: &[Some(super::attachment(
                            &canvas.view,
                            wgpu::LoadOp::Load,
                        ))],
                        ..Default::default()
                    });
                    if let Some([x, y, w, h]) = dirty {
                        pass.set_scissor_rect(x, y, w, h);
                    }
                    self.ink.paint(&mut pass, stage.ink.clone());
                }
            }
            if rendered {
                trace.mark(encoder, super::GpuPhase::Ink);
            }
            if i < last {
                self.upper_frost
                    .invalidate_source(if inner { content } else { target });
                self.resident[slot] = Some(i);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_regions_preserve_fringe_and_coalesce_a_bridge() {
        let area = [0, 0, 2049, 1301];
        let bounds = [
            [0., 0., 50., 70.],
            [2015., 1210.5, 2049., 1301.],
            [640., 0., 720.2, 70.],
            [49., 0., 641., 70.],
        ];
        let plan = Regions::plan(area, bounds.into_iter(), (2049, 1301));
        assert_eq!(plan.as_slice().len(), 2);
        assert!(plan.as_slice().contains(&[0, 0, 722, 71]));
        assert!(plan.as_slice().contains(&[2014, 1209, 35, 92]));
    }

    #[test]
    fn dense_or_fragmented_tiles_use_a_single_copy() {
        let area = [0, 0, 3840, 2160];
        let dense = [[0., 0., 3840., 1100.], [0., 1090., 3840., 2160.]];
        let fragmented = (0..9).map(|i| {
            let x = i as f32 * 450.;
            [x, 0., x + 24., 2160.]
        });
        for plan in [
            Regions::plan(area, dense.into_iter(), (3840, 2160)),
            Regions::plan(area, fragmented, (3840, 2160)),
        ] {
            assert_eq!(plan.as_slice(), &[area]);
        }
    }

    #[test]
    fn tile_grows_immediately_and_reclaims_unused_area_after_motion() {
        let mut quiet = 0;
        let full = (3839, 2159);
        let small = tile_size((0, 0), [30, 50, 201, 97], full);
        assert_eq!(small, (256, 128));
        assert_eq!(tile_size(small, [0, 0, 3839, 2159], full), full);
        assert_eq!(fit_tile(small, full, &mut quiet), full);
        for _ in 0..59 {
            assert_eq!(fit_tile(full, small, &mut quiet), full);
        }
        assert_eq!(fit_tile(full, full, &mut quiet), full);
        assert_eq!(quiet, 0);
        for _ in 0..59 {
            assert_eq!(fit_tile(full, small, &mut quiet), full);
        }
        assert_eq!(fit_tile(full, small, &mut quiet), small);
    }
}

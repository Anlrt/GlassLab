//! A pass sees the flattened result of all preceding glass and ink. Keep at
//! most two full-sized intermediate images, irrespective of optical depth.
use super::{
    Drawing, Frame, Gpu, ImageTarget, Renderer, Size, frost::Frost, ink::Brush, native::PassKind,
    texture,
};
use crate::optics::Vec2;
use std::ops::Range;
use wgpu::{CommandEncoder, Device, TextureFormat, TextureUsages, TextureView};

pub(super) struct Bounds {
    min: Vec2,
    max: Vec2,
}
impl Bounds {
    pub fn include(&mut self, min: Vec2, max: Vec2) {
        self.min = self.min.min(min);
        self.max = self.max.max(max);
    }

    fn patch(stage: &Stage, ink: &Brush, size: Size) -> Option<[u32; 4]> {
        let mut b = Self {
            min: Vec2::splat(f32::INFINITY),
            max: Vec2::splat(f32::NEG_INFINITY),
        };
        stage.renderer.extend_bounds(&mut b);
        ink.extend_bounds(stage.ink.clone(), &mut b);
        let [x, y] = (b.min - 1.).as_uvec2().to_array();
        let [right, bottom] = (b.max.ceil() + 1.).as_uvec2().to_array();
        let w = right.min(size.0).saturating_sub(x);
        let h = bottom.min(size.1).saturating_sub(y);
        // Prefer a discard over a large load. An empty patch is rare (all
        // geometry culled) and can safely fall back to a normal copy.
        (w > 0
            && h > 0
            && u64::from(w) * u64::from(h) * 4 < u64::from(size.0) * u64::from(size.1) * 3)
            .then_some([x, y, w, h])
    }
}

struct Stage {
    renderer: Renderer,
    planes: Range<usize>,
    ink: Range<u32>,
    ink_same: bool,
}
impl Stage {
    fn new(renderer: Renderer) -> Self {
        Self {
            renderer,
            planes: 0..0,
            ink: 0..0,
            ink_same: false,
        }
    }
}

pub(super) struct Stack {
    stages: Vec<Stage>,
    ink: Brush,
    upper_frost: Frost,
    images: [Option<ImageTarget>; 2],
    // Which complete prefix of the previous drawing is still in each image?
    resident: [Option<usize>; 2],
    source: Option<TextureView>,
    size: Size,
}

impl Stack {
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

    pub fn new(device: &Device, format: TextureFormat) -> Self {
        let base = Renderer::new(device, format);
        Self {
            upper_frost: base.shared_frost(),
            stages: vec![Stage::new(base)],
            ink: Brush::new(device, format),
            images: [None, None],
            resident: [None, None],
            source: None,
            size: (0, 0),
        }
    }

    pub fn release_overlay(&mut self) {
        self.stages.truncate(1);
        self.images = [None, None];
        self.resident = [None, None];
        self.upper_frost.release();
    }

    pub fn release_targets(&mut self) {
        self.release_overlay();
        self.stages[0].renderer.release_targets();
        self.source = None;
    }

    fn prepare(&mut self, gpu: &Gpu, frame: &Drawing) -> usize {
        self.ink.prepare(&gpu.device, &gpu.queue, frame);
        let mut count = 0;
        let mut planes = frame.planes().enumerate().peekable();
        while let Some((start, (scene, _))) = planes.next() {
            if count == self.stages.len() {
                let top = self.stages[0].renderer.clear_layer(&gpu.device);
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
        // A two-plane scene can stay visible indefinitely after leaving the
        // mixer. Give its second scratch image back immediately. For a single
        // plane the app's short Tab grace period ends in release_overlay().
        if count == 2 && self.images[1].take().is_some() {
            self.upper_frost.release();
            self.resident[1] = None;
        }
        count
    }

    pub fn encode(
        &mut self,
        gpu: &Gpu,
        encoder: &mut CommandEncoder,
        frame: &Drawing,
        input: Frame<'_>,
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
        let count = self.prepare(gpu, frame);
        let last = count - 1;
        let format = self.stages[0].renderer.format;
        for image in self.images.iter_mut().take(last) {
            image.get_or_insert_with(|| {
                texture(
                    &gpu.device,
                    size,
                    format,
                    TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                )
            });
        }

        // Reuse the deepest complete prefix that survived the previous frame.
        // Never skip the final target, which may be a fresh swapchain image.
        let retained = self.resident[0] == Some(0) && self.stages[0].ink_same;
        let prefix = self.stages[..last]
            .iter()
            .take_while(|s| s.ink_same && s.renderer.unchanged())
            .count();
        let mut start = 0;
        for slot in &mut self.resident {
            if let Some(i) = *slot
                && i < prefix
            {
                start = start.max(i + 1);
            } else {
                *slot = None;
            }
        }

        for i in start..count {
            let content = if i == 0 {
                input.content
            } else {
                &self.images[(i - 1) % 2].as_ref().unwrap().view
            };
            let target = if i == last {
                input.target
            } else {
                &self.images[i % 2].as_ref().unwrap().view
            };
            let pass_kind = if i == 0 {
                PassKind::Base {
                    retained: retained && last > 0,
                }
            } else {
                // In the alternating pair, image i-2 agrees with image i-1
                // everywhere except the latter's painted glass, shadows and ink.
                let patch = if i < last && i >= 2 && self.resident[i % 2] == Some(i - 2) {
                    Bounds::patch(&self.stages[i - 1], &self.ink, size)
                } else {
                    None
                };
                PassKind::Upper {
                    frost: &mut self.upper_frost,
                    patch,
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
            if let Some(mut pass) =
                stage
                    .renderer
                    .encode(&gpu.device, &gpu.queue, encoder, &surface, pass_kind)
            {
                self.ink.paint(&mut pass, stage.ink.clone());
            }
            if i < last {
                self.upper_frost.invalidate_source(target);
                self.resident[i % 2] = Some(i);
            }
        }
    }
}

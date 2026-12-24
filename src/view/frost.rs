//! A single low-pass pyramid shared by all surfaces on the same backdrop.
//! Mip zero is half size. For exact halvings the variance in source pixels
//! at mip m is 0.75 + 1.75 * sum(4^i, i=1..=m), before reconstruction.
use super::{RGBA, Size, attachment};
use wgpu::*;

pub(super) struct Frost {
    pipeline: RenderPipeline,
    sampler: Sampler,
    cache: Option<Chain>,
}

struct Chain {
    source: TextureView,
    size: Size,
    blurred: TextureView,
    steps: Vec<(BindGroup, TextureView)>,
    // Consecutive levels built for the current pixels of the source.
    valid: usize,
}

fn layout((width, height): Size) -> (Extent3d, u32) {
    let size = Extent3d {
        width: (width / 2).max(1),
        height: (height / 2).max(1),
        depth_or_array_layers: 1,
    };
    (size, 1 + size.width.max(size.height).ilog2().min(7))
}

impl Frost {
    // Both layers use the same GPU program, but their cached pixels differ.
    pub(super) fn separate_cache(&self) -> Self {
        Self {
            pipeline: self.pipeline.clone(),
            sampler: self.sampler.clone(),
            cache: None,
        }
    }

    pub(super) fn release(&mut self) {
        self.cache = None;
    }

    pub(super) fn invalidate(&mut self) {
        if let Some(chain) = &mut self.cache {
            chain.valid = 0;
        }
    }

    pub(super) fn new(device: &Device) -> Self {
        let module = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Frost"),
            source: ShaderSource::Wgsl(include_str!("frost.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("Frost downsample"),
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
        let sampler = device.create_sampler(&SamplerDescriptor {
            label: Some("Frost bilinear"),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        Self {
            pipeline,
            sampler,
            cache: None,
        }
    }

    fn allocate(&self, device: &Device, source: &TextureView, size: Size) -> Chain {
        let (extent, count) = layout(size);
        let texture = device.create_texture(&TextureDescriptor {
            label: Some("Frost levels"),
            size: extent,
            mip_level_count: count,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: RGBA,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let layout = self.pipeline.get_bind_group_layout(0);
        let mut steps = Vec::with_capacity(count as usize);
        let mut input = source.clone();
        for level in 0..count {
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: Some("Frost input"),
                layout: &layout,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(&input),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            // Disjoint single-mip views let each pass read its predecessor
            // while writing the next level of the same texture.
            input = texture.create_view(&TextureViewDescriptor {
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            });
            steps.push((group, input.clone()));
        }
        Chain {
            source: source.clone(),
            size,
            blurred: texture.create_view(&Default::default()),
            steps,
            valid: 0,
        }
    }

    /// Set dirty when the contents of the same backdrop view have changed.
    pub(super) fn prepare(
        &mut self,
        device: &Device,
        encoder: &mut CommandEncoder,
        backdrop: &TextureView,
        size: Size,
        dirty: bool,
        max_frost_px: f32,
    ) -> &TextureView {
        let rebuild = self
            .cache
            .as_ref()
            .is_none_or(|old| old.size != size || &old.source != backdrop);
        if rebuild {
            self.cache = Some(self.allocate(device, backdrop, size));
        }
        if dirty {
            self.invalidate();
        }
        let chain = self.cache.as_mut().expect("frost chain allocated");
        let needed = levels_needed(max_frost_px).min(chain.steps.len());
        if chain.valid < needed {
            for (level, (group, output)) in chain
                .steps
                .iter()
                .enumerate()
                .take(needed)
                .skip(chain.valid)
            {
                let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                    label: Some("Frost downsample"),
                    color_attachments: &[Some(attachment(output, LoadOp::Clear(Color::BLACK)))],
                    ..Default::default()
                });
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, group, &[]);
                // Select the kernel by first instance, avoiding per-mip uniforms.
                let level = level as u32;
                pass.draw(0..3, level..level + 1);
            }
            chain.valid = needed;
        }
        &chain.blurred
    }
}

// Upper bound on the LOD in native.wgsl::through, including the footprint
// of a clear edge. Round up at each power-of-four threshold, with a small
// safety margin for differences between the driver and CPU math.
fn levels_needed(frost: f32) -> usize {
    let sigma = (0.64 * frost).max(1.95);
    let variance = (sigma * sigma + 1.58) * 1.001;
    let mut levels = 2;
    let mut threshold = 3.68 * 4.;
    while levels < 8 && variance >= threshold {
        levels += 1;
        threshold *= 4.;
    }
    levels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractional_lod_never_reads_an_unbuilt_level() {
        assert_eq!(levels_needed(0.), 2);
        assert_eq!(levels_needed(24.), 5);
        for i in 0..=8192 {
            let frost = i as f32 / 16.;
            let sigma = (0.64 * frost).max(1.95);
            let lod = (0.5 * ((sigma * sigma + 1.58) / 3.68).log2()).clamp(0., 7.);
            assert!(levels_needed(frost) > lod.ceil() as usize);
        }
    }

    #[test]
    #[ignore = "requires a graphics adapter"]
    fn odd_reductions_reject_stripes_in_both_axes() -> std::io::Result<()> {
        use crate::view::{Capture, Gpu, instance, texture};
        let gpu = Gpu::new(&instance(), None)?;
        // Height is odd on the first pass, width on the second. Red stripes
        // have a two-row period. Green has a four-column period after pass one.
        let size = (270, 135);
        let src = texture(
            &gpu.device,
            size,
            RGBA,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        );
        let stripes = image::RgbaImage::from_fn(size.0, size.1, |x, y| {
            image::Rgba([(y % 2) as u8 * 255, (x / 4 % 2) as u8 * 255, 96, 255])
        });
        gpu.queue.write_texture(
            src.texture.as_image_copy(),
            stripes.as_raw(),
            TexelCopyBufferLayout {
                bytes_per_row: Some(size.0 * 4),
                ..Default::default()
            },
            src.texture.size(),
        );
        // Redirect only the final pass to a readable test target.
        let capture = Capture::new(&gpu, (size.0 / 4, size.1 / 4));
        let mut frost = Frost::new(&gpu.device);
        let mut chain = frost.allocate(&gpu.device, &src.view, size);
        chain.steps.truncate(2);
        chain.steps[1].1 = capture.target().clone();
        frost.cache = Some(chain);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        frost.prepare(&gpu.device, &mut encoder, &src.view, size, true, 0.);
        gpu.queue.submit([encoder.finish()]);
        // A 50% linear signal encodes to sRGB 188. Skip the clamp-to-edge zone.
        let output = capture.read(&gpu)?;
        for y in 2..output.height() - 2 {
            for x in 2..output.width() - 2 {
                let [r, g, b, _] = output[(x, y)].0;
                assert!(
                    r.abs_diff(188) <= 3 && g.abs_diff(188) <= 3,
                    "{x} {y}: {r} {g}"
                );
                assert!(b.abs_diff(96) <= 2);
            }
        }
        Ok(())
    }

    #[test]
    fn mip_sizes_keep_both_axes_and_limit_the_chain() {
        for (src, expected) in [
            ((1, 1), (1, 1, 1)),
            ((3, 1), (1, 1, 1)),
            ((1, 19), (1, 9, 4)),
            ((127, 41), (63, 20, 6)),
            ((257, 1), (128, 1, 8)),
            ((3840, 2160), (1920, 1080, 8)),
        ] {
            let (size, count) = layout(src);
            assert_eq!((size.width, size.height, count), expected);
        }
    }
}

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
    regions: [Option<[u32; 4]>; 8],
}

pub(super) struct Filter {
    pub max_frost: f32,
    /// Bounds of all sampled rays in source pixels, including dispersion.
    /// The base uses a complete cache so it can be reused as glass moves.
    pub rays: Option<[f32; 4]>,
}

// Work backwards. The cubic reconstruction can touch two neighbours and
// the downsample can touch three. Each finer level must cover the entire
// requested rectangle of the coarser one, even across odd-sized reductions.
fn regions(size: Size, levels: usize, rays: Option<[f32; 4]>) -> [Option<[u32; 4]>; 8] {
    let mut result = [None; 8];
    let Some([x, y, right, bottom]) = rays else {
        return result;
    };
    let mut uv = [
        x / size.0 as f32,
        y / size.1 as f32,
        right / size.0 as f32,
        bottom / size.1 as f32,
    ];
    for level in (0..levels).rev() {
        let w = (size.0 >> (level + 1)).max(1);
        let h = (size.1 >> (level + 1)).max(1);
        let edge = |coord: f32, span: u32, high: bool| {
            let p = coord * span as f32;
            let pixel = if high { p.ceil() + 4. } else { p.floor() - 4. };
            (pixel as u32).min(span)
        };
        let x = edge(uv[0], w, false);
        let y = edge(uv[1], h, false);
        let r = edge(uv[2], w, true);
        let b = edge(uv[3], h, true);
        if x == 0 && y == 0 && r == w && b == h {
            break;
        }
        result[level] = Some([x, y, r - x, b - y]);
        uv = [
            x as f32 / w as f32,
            y as f32 / h as f32,
            r as f32 / w as f32,
            b as f32 / h as f32,
        ];
    }
    result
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

    fn input_group(&self, device: &Device, input: &TextureView) -> BindGroup {
        let layout = self.pipeline.get_bind_group_layout(0);
        device.create_bind_group(&BindGroupDescriptor {
            label: Some("Frost input"),
            layout: &layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(input),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }

    pub(super) fn invalidate_source(&mut self, view: &TextureView) {
        if self.cache.as_ref().is_some_and(|c| &c.source == view) {
            self.invalidate();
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
        let mut steps = Vec::with_capacity(count as usize);
        let mut input = source.clone();
        for level in 0..count {
            let group = self.input_group(device, &input);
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
            regions: [None; 8],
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
        filter: Filter,
    ) -> (&TextureView, bool) {
        let rebuild = self.cache.as_ref().is_none_or(|old| old.size != size);
        if rebuild {
            self.cache = Some(self.allocate(device, backdrop, size));
        } else if self
            .cache
            .as_ref()
            .is_some_and(|old| &old.source != backdrop)
        {
            // Only level zero reads the external source. Preserve the allocation
            // and all bind groups between subsequent levels.
            let group = self.input_group(device, backdrop);
            let chain = self.cache.as_mut().unwrap();
            chain.source = backdrop.clone();
            chain.steps[0].0 = group;
            chain.valid = 0;
        }
        if dirty {
            self.invalidate();
        }
        let chain = self.cache.as_mut().expect("frost chain allocated");
        let needed = levels_needed(filter.max_frost).min(chain.steps.len());
        let bounds = regions(size, needed, filter.rays);
        if bounds != chain.regions {
            chain.regions = bounds;
            chain.valid = 0;
        }
        let generated = chain.valid < needed;
        if generated {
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
                if let Some([x, y, w, h]) = chain.regions[level] {
                    pass.set_scissor_rect(x, y, w, h);
                }
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, group, &[]);
                // Select the kernel by first instance, avoiding per-mip uniforms.
                let level = level as u32;
                pass.draw(0..3, level..level + 1);
            }
            chain.valid = needed;
        }
        (&chain.blurred, generated)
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
    fn cropped_mips_cover_finer_taps_even_at_odd_sizes() {
        let size = (3839, 2159);
        assert_eq!(regions(size, 3, None), [None; 8]);
        let rects = regions(size, 4, Some([500., 800., 760., 990.]));
        assert!(rects[0].unwrap()[2] < 300);
        for i in 1..4 {
            let [x, y, w, h] = rects[i].unwrap();
            let [sx, sy, sw, sh] = rects[i - 1].unwrap();
            for (a, b, lo, hi, span) in [
                (x, x + w, sx, sx + sw, size.0),
                (y, y + h, sy, sy + sh, size.1),
            ] {
                let ratio = (span >> i) as f32 / (span >> (i + 1)) as f32;
                assert!(lo as f32 <= a as f32 * ratio - 3.);
                assert!(hi as f32 >= b as f32 * ratio + 3.);
            }
        }
        let borders = regions((1, 9), 3, Some([-20., -50., 2., 11.]));
        assert_eq!(borders, [None; 8]);
    }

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
        frost.prepare(
            &gpu.device,
            &mut encoder,
            &src.view,
            size,
            true,
            Filter {
                max_frost: 0.,
                rays: None,
            },
        );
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

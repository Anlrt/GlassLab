//! A single low-pass pyramid shared by all surfaces on the same backdrop.
//! At exact halvings the input variances of the narrow and wide kernels
//! are 0.75 and 1.75 source texels squared, before reconstruction.
use super::{RGBA, Size, attachment};
use wgpu::*;

/// Resolution of the first **filtered** backdrop level on each axis.
/// The sharp source, geometry, ink and output always stay at full resolution.
/// This setting survives resize and target release. Apply it again when
/// constructing a replacement renderer on a new device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BackdropScale {
    /// Begin at 1/2 size with the narrow filter. Best for fine detail.
    #[default]
    Half,
    /// Begin at 1/4 size with the wider filter. Uses about a quarter of
    /// the pyramid memory. Fine patterns and light frost can look different.
    Quarter,
}

pub(super) struct Frost {
    pipeline: RenderPipeline,
    sampler: Sampler,
    cache: Option<Chain>,
    scale: BackdropScale,
}

type Region = Option<[u32; 4]>;

struct Chain {
    source: TextureView,
    size: Size,
    blurred: TextureView,
    steps: Vec<(BindGroup, TextureView)>,
    // Consecutive levels built for the current pixels of the source.
    valid: usize,
    regions: [Region; 8],
}

// None denotes a full mip. Keep the *drawn* footprint on cache hits, so a
// shrink followed by a small expansion does not discard still-valid texels.
fn covers(have: Region, want: Region) -> bool {
    match (have, want) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some([x, y, w, h]), Some([u, v, a, b])) => {
            x <= u && y <= v && u + a <= x + w && v + b <= y + h
        }
    }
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
fn regions(size: Size, scale: BackdropScale, levels: usize, rays: Option<[f32; 4]>) -> [Region; 8] {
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
    let (extent, _) = layout(size, scale);
    for level in (0..levels).rev() {
        let w = (extent.width >> level).max(1);
        let h = (extent.height >> level).max(1);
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

fn layout((width, height): Size, scale: BackdropScale) -> (Extent3d, u32) {
    let divisor = match scale {
        BackdropScale::Half => 2,
        BackdropScale::Quarter => 4,
    };
    let size = Extent3d {
        width: (width / divisor).max(1),
        height: (height / divisor).max(1),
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
            scale: self.scale,
        }
    }

    pub(super) fn scale(&self) -> BackdropScale {
        self.scale
    }

    pub(super) fn set_scale(&mut self, scale: BackdropScale) {
        if self.scale != scale {
            self.release();
            self.scale = scale;
        }
    }

    pub(super) fn release(&mut self) {
        self.cache = None;
    }

    // The sibling uses a clone of this pipeline. Transfer storage only,
    // never the assumption that its old source pixels are still valid.
    pub(super) fn recycle_from(&mut self, sibling: &mut Self) {
        if self.cache.is_none() && self.scale == sibling.scale {
            self.cache = sibling.cache.take();
            self.invalidate();
        }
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
            scale: BackdropScale::default(),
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
        let (extent, count) = layout(size, self.scale);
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
        let needed = levels_needed(filter.max_frost, self.scale).min(chain.steps.len());
        let bounds = regions(size, self.scale, needed, filter.rays);
        // regions() includes the finer taps of each coarser level. A valid
        // prefix can feed the first missing pass. Its clear invalidates any
        // remaining levels outside the new request.
        if let Some(first) =
            (0..chain.valid.min(needed)).find(|&level| !covers(chain.regions[level], bounds[level]))
        {
            chain.valid = first;
        }
        let generated = chain.valid < needed;
        if generated {
            chain.regions[chain.valid..needed].copy_from_slice(&bounds[chain.valid..needed]);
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
                // A direct 4:1 reduction needs the wide kernel (zeros at
                // periods 2 and 4) even for its first pass.
                let wide = u32::from(level > 0 || self.scale == BackdropScale::Quarter);
                pass.draw(0..3, wide..wide + 1);
            }
            chain.valid = needed;
        }
        (&chain.blurred, generated)
    }
}

// Upper bound on the LOD in native.wgsl::through, including the footprint
// of a clear edge. Round up at each power-of-four threshold, with a small
// safety margin for differences between the driver and CPU math.
fn levels_needed(frost: f32, scale: BackdropScale) -> usize {
    let sigma = (0.64 * frost).max(1.95);
    // See native.wgsl::through for the matching reconstruction variances.
    let (mut threshold, offset) = match scale {
        BackdropScale::Half => (3.68, 1.58),
        BackdropScale::Quarter => (14.666_667, 7.583_333),
    };
    let variance = (sigma * sigma + offset) * 1.001;
    let mut levels = 1;
    while levels < 8 && variance >= threshold {
        levels += 1;
        threshold *= 4.;
    }
    levels
}

#[cfg(test)]
mod tests {
    use super::*;
    use BackdropScale::{Half, Quarter};

    #[test]
    #[ignore = "requires a graphics adapter"]
    fn a_shrinking_lens_reuses_frost_until_a_ray_or_source_changes() -> std::io::Result<()> {
        use crate::view::{Gpu, instance, texture};
        let gpu = Gpu::new(&instance(), None)?;
        let size = (1279, 719);
        let src = texture(&gpu.device, size, RGBA, TextureUsages::TEXTURE_BINDING);
        let mut frost = Frost::new(&gpu.device);
        for scale in [Half, Quarter] {
            frost.set_scale(scale);
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            let wide = Some([310., 180., 860., 540.]);
            let small = Some([433., 220., 710., 425.]);
            let shift = Some([100., 160., 890., 580.]);
            let mut rebuild = |rays, max_frost, dirty| {
                frost
                    .prepare(
                        &gpu.device,
                        &mut encoder,
                        &src.view,
                        size,
                        dirty,
                        Filter { max_frost, rays },
                    )
                    .1
            };
            assert!(rebuild(wide, 11., true));
            assert!(!rebuild(small, 4., false));
            assert!(!rebuild(wide, 11., false));
            assert!(rebuild(shift, 11., false));
            assert!(rebuild(None, 11., false));
            assert!(!rebuild(small, 11., false));
            assert!(rebuild(small, 11., true));
            assert!(rebuild(wide, 11., false));
            gpu.queue.submit([encoder.finish()]);
        }
        Ok(())
    }

    #[test]
    fn cropped_mips_cover_finer_taps_even_at_odd_sizes() {
        let size = (3839, 2159);
        assert_eq!(regions(size, Half, 3, None), [None; 8]);
        let rays = Some([500., 800., 760., 990.]);
        let rects = regions(size, Half, 4, rays);
        assert_eq!(rects[1..4], regions(size, Quarter, 3, rays)[..3]);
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
        let borders = regions((1, 9), Half, 3, Some([-20., -50., 2., 11.]));
        assert_eq!(borders, [None; 8]);
    }

    #[test]
    fn fractional_lod_never_reads_an_unbuilt_level() {
        assert_eq!(levels_needed(0., Half), 2);
        assert_eq!(levels_needed(0., Quarter), 1);
        assert_eq!(levels_needed(24., Half), 5);
        assert_eq!(levels_needed(24., Quarter), 4);
        for i in 0..=8192 {
            let frost = i as f32 / 16.;
            let sigma = (0.64 * frost).max(1.95);
            for (scale, step, offset) in [(Half, 3.68, 1.58), (Quarter, 14.666_667, 7.583_333)] {
                let lod = (0.5 * ((sigma * sigma + offset) / step).log2()).clamp(0., 7.);
                assert!(levels_needed(frost, scale) > lod.ceil() as usize);
            }
        }
    }

    #[test]
    #[ignore = "requires a graphics adapter"]
    fn odd_reductions_reject_stripes_in_both_axes() -> std::io::Result<()> {
        use crate::view::{Capture, Gpu, instance, texture};
        let gpu = Gpu::new(&instance(), None)?;
        // Height is odd on the first pass, width on the second.
        let size = (270, 135);
        let src = texture(
            &gpu.device,
            size,
            RGBA,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        );
        let mut frost = Frost::new(&gpu.device);
        // Red has a two-row period. Green has a four-column period at
        // the input to the wide filter, including a direct 4:1 reduction.
        for (scale, passes, half_period) in [(Half, 2, 4), (Quarter, 1, 2)] {
            frost.set_scale(scale);
            let stripes = image::RgbaImage::from_fn(size.0, size.1, |x, y| {
                image::Rgba([
                    (y % 2) as u8 * 255,
                    (x / half_period % 2) as u8 * 255,
                    96,
                    255,
                ])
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
            let mut chain = frost.allocate(&gpu.device, &src.view, size);
            chain.steps.truncate(passes);
            chain.steps[passes - 1].1 = capture.target().clone();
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
                        "{scale:?} {x} {y}: {r} {g}"
                    );
                    assert!(b.abs_diff(96) <= 2);
                }
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a graphics adapter and Windows fonts"]
    fn backdrop_scale_rebuilds_retained_layers() -> std::io::Result<()> {
        use crate::optics::{Glass, Material, Rect};
        use crate::view::{Capture, Drawing, Gpu, Studio, instance};
        let gpu = Gpu::new(&instance(), None)?;
        let mut studio = Studio::new(&gpu.device, RGBA);
        assert_eq!(studio.backdrop_scale(), Half);
        for size in [(287, 177), (321, 199)] {
            let mut scene = Drawing::new(size, 1., 2);
            let material = Material {
                frost: 4.,
                ..Material::clear()
            };
            scene
                .scene
                .add(Glass::new(Rect::new(5., 6., 181., 131.)).material(material));
            scene
                .accents
                .add(Glass::new(Rect::new(150., 70., 112., 100.)).material(material));
            let target = Capture::new(&gpu, size);
            let mut baseline = None;
            for scale in [Half, Quarter, Half] {
                studio.set_backdrop_scale(scale);
                studio.draw(&gpu, target.target(), &scene);
                let cached = target.read(&gpu)?;
                if let Some(first) = &baseline {
                    assert_eq!(&cached == first, scale == Half);
                } else {
                    baseline = Some(cached.clone());
                }
                studio.release_targets();
                assert_eq!(studio.backdrop_scale(), scale);
                studio.draw(&gpu, target.target(), &scene);
                assert!(cached == target.read(&gpu)?, "stale pixels at {scale:?}");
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
            let (size, count) = layout(src, Half);
            assert_eq!((size.width, size.height, count), expected);
            let (quarter, count) = layout(src, Quarter);
            assert_eq!(quarter.width, (size.width / 2).max(1));
            assert_eq!(quarter.height, (size.height / 2).max(1));
            assert!((1..=8).contains(&count));
        }
    }
}

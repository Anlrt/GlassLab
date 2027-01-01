//! Glass Lab rasterizer. One background triangle and one cropped quad per optical
//! layer. The optical field of a fused cluster is evaluated only within its bounds.
use super::{Ink, Size, attachment, frost::Frost};
use crate::optics::{Appearance, Glass, GlassRole, Scene, Vec2};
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
    profiles: [f32; 4],
    response: [f32; 4],
    treatment: [f32; 4],
}

// Keep presentation in the retained sheet data. A preference change must
// invalidate the exact same pixels as a material change, including in tiles.
fn treatment(glass: &Glass, appearance: Appearance) -> [f32; 4] {
    if appearance == Appearance::default() {
        return [0.; 4];
    }
    let light = match glass.role {
        GlassRole::Surface => glass.material.finish.adaptation < 0.,
        GlassRole::LightSurface | GlassRole::Handle => true,
        GlassRole::Overlay => false,
    };
    [
        appearance.reduce_transparency.into(),
        appearance.increase_contrast.into(),
        light.into(),
        glass.overlay_strength().unwrap_or(-1.),
    ]
}

#[derive(Clone, Copy, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub(super) struct Part {
    pub(super) rect: [f32; 4],
    corner: [f32; 4],
    flow: [f32; 4],
    curve: [f32; 4],
}

impl Part {
    pub(super) fn new(glass: &crate::optics::Glass, scale: f32) -> Self {
        let r = glass.rect;
        let center = r.center() * scale;
        let half = Vec2::new(r.width, r.height) * 0.5;
        let (radius, curve) = glass.shape.contour(half).gpu(scale);
        let half = half * scale;
        let (shift, across) = glass.flow_map();
        let [a, b, d] = glass.stretch_matrix();
        Self {
            rect: [center.x, center.y, half.x, half.y],
            corner: [radius, d, -b, a],
            curve,
            flow: [
                shift.x * scale,
                shift.y * scale,
                across.x / scale,
                across.y / scale,
            ],
        }
    }
}

#[derive(Default)]
struct Batch {
    surfaces: Vec<SurfaceData>,
    parts: Vec<Part>,
    opaque: bool,
    model: OpticalModel,
    reflection_shift: Vec2,
}
impl Batch {
    fn ray_bounds(&self) -> [f32; 4] {
        let mut min = Vec2::splat(f32::INFINITY);
        let mut max = -min;
        for surface in &self.surfaces {
            let [x, y, r, b] = surface.bounds;
            // Classic bounds its displaced rays by 2.37 * depth.
            // Enhanced bounds the blue index by 1.96 and adds at most
            // 0.105 * depth for the shallow interior lens. The extra two
            // pixels include the directional reconstruction taps.
            // The projected return ray also sees light below the surface.
            // Its vertical displacement is bounded by twice the outer depth.
            let outer = match self.model {
                OpticalModel::Classic | OpticalModel::Enhanced => surface.profiles[1],
                _ => 2. * surface.profiles[1],
            };
            let pad = (2.5 * surface.optics[1] + outer).max(1.7 * surface.profiles[3]) + 2.;
            min = min.min(Vec2::new(x, y) - pad);
            max = max.max(Vec2::new(r, b) + pad);
        }
        [min.x, min.y, max.x, max.y]
    }

    fn prepare(&mut self, scene: &Scene, scale: f32, size: Size) {
        self.surfaces.clear();
        self.parts.clear();
        let appearance = scene.appearance();
        self.opaque = appearance.reduce_transparency;
        self.reflection_shift = if self.model == OpticalModel::Projected && !self.opaque {
            scene.reflection_shift()
        } else {
            Vec2::ZERO
        };
        let limit = Vec2::new(size.0 as f32, size.1 as f32);
        let source = scene.light_degrees.to_radians();
        let (sin, cos) = source.sin_cos();
        for layer in scene.paint_order() {
            let first = self.parts.len();
            let mut min = Vec2::splat(f32::INFINITY);
            let mut max = -min;
            let mut smallest = f32::INFINITY;
            for glass in &layer.parts {
                let part = Part::new(glass, scale);
                let [x, y, w, h] = part.rect;
                let center = Vec2::new(x, y);
                let half = Vec2::new(w, h);
                let shift = Vec2::new(part.flow[0], part.flow[1]);
                let [_, d, b, a] = part.corner;
                // |t| <= 1 on the contour, hence |t² - 1/4| <= 3/4.
                let swept = half + shift.abs() * 0.75;
                let extent = Vec2::new(
                    a * swept.x + b.abs() * swept.y,
                    b.abs() * swept.x + d * swept.y,
                );
                min = min.min(center - extent);
                max = max.max(center + extent);
                smallest = smallest.min(half.min_element());
                self.parts.push(part);
            }
            // Do not inflate a group while its smallest member is appearing.
            let join = if layer.parts.len() > 1 {
                (layer.spacing * scale).min(smallest * 0.85)
            } else {
                0.
            };
            let m = layer.parts[0].material;
            let sh = m.shadow;
            let blur = (sh.blur * scale).max(0.5);
            let dy = sh.offset_y * scale;
            if self.model == OpticalModel::Projected {
                // Only the projected silhouette moves with the vertical offset.
                // A two-part smooth union can protrude by at most join/4
                // in field units. Keep the full allowance for deformed groups.
                let simple_pair = layer.parts.len() == 2
                    && self.parts[first..].iter().all(|p| {
                        p.flow[..2] == [0., 0.] && p.corner[1..] == [1., 0., 1.] && p.curve[2] == 0.
                    });
                let pad = 2. + if simple_pair { 0.25 * join } else { join };
                let cast = sh.opacity > 0.;
                let margin = pad + if cast { 3. * blur.max(1.) } else { 0. };
                let offset = Vec2::new(0., if cast { dy } else { 0. });
                min = min - margin + offset.min(Vec2::ZERO);
                max = max + margin + offset.max(Vec2::ZERO);
            } else {
                let margin = 2. + blur * 3. + dy.abs() + join;
                min -= Vec2::splat(margin);
                max += Vec2::splat(margin);
            }
            min = min.max(Vec2::ZERO);
            max = max.min(limit);
            if min.x >= max.x || min.y >= max.y {
                self.parts.truncate(first);
                continue;
            }
            self.surfaces.push(SurfaceData {
                bounds: [min.x, min.y, max.x, max.y],
                optics: [
                    m.refraction.clamp(0., 1.),
                    (m.depth * scale).max(0.),
                    if self.opaque { 0. } else { m.frost * scale },
                    m.dispersion.clamp(0., 1.),
                ],
                tint: m.tint.map_or([0.; 4], |c| Ink(c.rgb, c.alpha).linear()),
                lighting: [cos, sin, m.specular.clamp(0., 1.), m.dim.clamp(0., 1.)],
                shade: [dy, blur, sh.opacity.clamp(0., 1.), join],
                parts: [
                    first as u32,
                    layer.parts.len() as u32,
                    m.finish.key.clamp(0., 2.).to_bits(),
                    m.finish.fill.clamp(0., 2.).to_bits(),
                ],
                profiles: [
                    m.finish.inner_width.max(0.) * scale,
                    m.finish.outer.depth.max(0.) * scale,
                    m.finish.outer.width.max(0.) * scale,
                    m.finish.transition.max(0.) * scale,
                ],
                response: [
                    m.finish.edge_frost.clamp(0., 1.),
                    m.finish.bleed.clamp(0., 1.),
                    m.finish.adaptation.clamp(-1., 1.),
                    if m.finish.inner_width > 0. {
                        m.finish.width_weight.clamp(0., 1.)
                    } else {
                        0.
                    },
                ],
                treatment: treatment(&layer.parts[0], appearance),
            });
        }
    }
}

// A retained target always contains the previous complete base layer.
// Include old and new bounds so a moving or deleted shape leaves no trail.
// The bounds already include shadows, fusion and deformation.
impl Batch {
    fn damage(&self, old: &Self, size: Size) -> Option<[u32; 4]> {
        let mut min = Vec2::new(size.0 as f32, size.1 as f32);
        let mut max = Vec2::ZERO;
        for i in 0..self.surfaces.len().max(old.surfaces.len()) {
            let a = self.surfaces.get(i);
            let b = old.surfaces.get(i);
            if let (Some(a), Some(b)) = (a, b)
                && self.reflection_shift == old.reflection_shift
                && bytemuck::bytes_of(a) == bytemuck::bytes_of(b)
            {
                let [start, count, ..] = a.parts;
                let r = start as usize..(start + count) as usize;
                if bytemuck::cast_slice::<_, u8>(&self.parts[r.clone()])
                    == bytemuck::cast_slice::<_, u8>(&old.parts[r])
                {
                    continue;
                }
            }
            for sheet in a.into_iter().chain(b) {
                let [x, y, right, bottom] = sheet.bounds;
                min = min.min(Vec2::new(x, y));
                max = max.max(Vec2::new(right, bottom));
            }
        }
        if min.x >= max.x || min.y >= max.y {
            return None;
        }
        let [x, y] = (min - 1.).as_uvec2().to_array();
        let [right, bottom] = (max.ceil() + 1.).as_uvec2().to_array();
        Some([x, y, right.min(size.0) - x, bottom.min(size.1) - y])
    }
}

struct Bindings {
    source: TextureView,
    blurred: TextureView,
    backdrop: BindGroup,
    group: BindGroup,
}

pub(super) enum PassKind<'a> {
    Base {
        retained: bool,
    },
    Upper {
        frost: &'a mut Frost,
        tile: Option<(&'a super::stack::Regions, Size)>,
        patch: Option<[u32; 4]>,
        damage: Option<[u32; 4]>,
    },
}

/// Optical response of a complete drawing. Independent of profile schema 1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OpticalModel {
    /// Per-channel transmission, angle-dependent reflection and soft contact.
    Enhanced,
    /// Reference response from Glass Lab 0.3.0.
    Classic,
    /// Two-sided illumination and a projected shadow visible through the lens.
    #[default]
    Projected,
    /// Experimental illumination of clear glass over light artwork.
    #[cfg(feature = "study-optics")]
    Study,
}

// Separate pipelines keep the comparison out of the hot pixel path.
// Only the selected one runs. All optical planes share compiled programs.
#[derive(Clone)]
struct Programs {
    model: OpticalModel,
    enhanced: RenderPipeline,
    projected: RenderPipeline,
    projected_clear: RenderPipeline,
    classic: RenderPipeline,
    #[cfg(feature = "study-optics")]
    study: RenderPipeline,
    backdrop: RenderPipeline,
}
impl Programs {
    fn glass(&self, sharp: bool) -> &RenderPipeline {
        match self.model {
            OpticalModel::Enhanced => &self.enhanced,
            OpticalModel::Projected if sharp => &self.projected_clear,
            OpticalModel::Projected => &self.projected,
            OpticalModel::Classic => &self.classic,
            #[cfg(feature = "study-optics")]
            OpticalModel::Study => &self.study,
        }
    }
}

pub struct Renderer {
    pub(super) format: TextureFormat,
    programs: Programs,
    sampler: Sampler,
    frost: Frost,
    viewport: Buffer,
    last_viewport: Option<[f32; 12]>,
    surfaces: Buffer,
    parts: Buffer,
    bindings: Option<Bindings>,
    batch: Batch,
    previous: Batch,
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
        // Only the final material colour uses the optional short type. In
        // particular UVs, gradients and distance fields stay f32 even at 4K.
        let precision = if device.features().contains(Features::SHADER_F16) {
            "enable f16;\nalias Tone = f16;\n"
        } else {
            "alias Tone = f32;\n"
        };
        let optics = concat!(
            include_str!("contour.wgsl"),
            "\n",
            include_str!("native.wgsl"),
            "\n",
            include_str!("enhanced.wgsl"),
            "\n",
            include_str!("projected.wgsl"),
        );
        #[cfg(feature = "study-optics")]
        let experiment = include_str!("study.wgsl");
        #[cfg(not(feature = "study-optics"))]
        let experiment = "";
        let module = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Glass Lab optics"),
            source: ShaderSource::Wgsl([precision, optics, "\n", experiment].concat().into()),
        });
        let compile = |label, vertex, fragment, blend, clear| {
            device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some(label),
                layout: None,
                vertex: VertexState {
                    module: &module,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: PrimitiveState {
                    topology: PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                fragment: Some(FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    compilation_options: PipelineCompilationOptions {
                        constants: if clear { &[("sharp_only", 1.)] } else { &[] },
                        ..Default::default()
                    },
                    targets: &[Some(ColorTargetState {
                        format,
                        blend,
                        write_mask: ColorWrites::ALL,
                    })],
                }),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let backdrop = compile(
            "Glass Lab backdrop",
            "fullscreen",
            "copy_pixel",
            None,
            false,
        );
        let glass = |label, entry| {
            compile(
                label,
                "placement",
                entry,
                Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                false,
            )
        };
        let programs = Programs {
            model: OpticalModel::default(),
            classic: glass("Glass Lab classic", "optics"),
            #[cfg(feature = "study-optics")]
            study: glass("Glass Lab light study", "study"),
            enhanced: glass("Glass Lab enhanced", "enhanced"),
            projected: compile(
                "Glass Lab projected",
                "projected_placement",
                "projected",
                Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                false,
            ),
            projected_clear: compile(
                "Glass Lab projected clear",
                "projected_placement",
                "projected",
                Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                true,
            ),
            backdrop,
        };
        let sampler = device.create_sampler(&SamplerDescriptor {
            label: Some("Frost interpolation"),
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            mipmap_filter: MipmapFilterMode::Linear,
            ..Default::default()
        });
        Self::with_resources(device, format, programs, sampler, Frost::new(device))
    }

    // The top layer starts with clear controls. Reuse compiled shader state,
    // but allocate its own instance buffers for submission in the same frame.
    pub(super) fn clear_layer(&self, device: &Device) -> Self {
        Self::with_resources(
            device,
            self.format,
            self.programs.clone(),
            self.sampler.clone(),
            self.frost.separate_cache(),
        )
    }

    pub(super) fn shared_frost(&self) -> Frost {
        self.frost.separate_cache()
    }

    pub(super) fn recycle_frost(&mut self, upper: &mut Frost, single: bool) {
        if single && !self.batch.opaque && self.max_frost() > 0. {
            self.frost.recycle_from(upper);
        } else if !single && self.batch.surfaces.is_empty() {
            upper.recycle_from(&mut self.frost);
        }
    }

    fn with_resources(
        device: &Device,
        format: TextureFormat,
        programs: Programs,
        sampler: Sampler,
        frost: Frost,
    ) -> Self {
        let viewport = device.create_buffer(&BufferDescriptor {
            label: Some("Glass Lab viewport"),
            size: size_of::<[f32; 12]>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            format,
            programs,
            sampler,
            viewport,
            last_viewport: None,
            frost,
            surfaces: storage(device, "Glass layers", 4096),
            parts: storage(device, "Glass contours", 4096),
            batch: Batch::default(),
            previous: Batch::default(),
            bindings: None,
        }
    }

    /// Resolution of the filtered backdrop, independent of the output.
    pub fn backdrop_scale(&self) -> super::BackdropScale {
        self.frost.scale()
    }

    /// Replace the filtered backdrop lazily on the next draw.
    pub fn set_backdrop_scale(&mut self, scale: super::BackdropScale) {
        if self.frost.scale() != scale {
            self.bindings = None;
            self.frost.set_scale(scale);
        }
    }

    pub fn optical_model(&self) -> OpticalModel {
        self.programs.model
    }

    pub fn set_optical_model(&mut self, model: OpticalModel) {
        if self.programs.model != model {
            self.programs.model = model;
            // Implicit bind group layouts are private to each pipeline.
            self.bindings = None;
        }
    }

    /// Drop references to the input view and its derived textures.
    pub fn release_targets(&mut self) {
        self.bindings = None;
        self.frost.release();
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
        self.prepare(scene, frame.scale, frame.size);
        self.encode(
            device,
            queue,
            encoder,
            frame,
            PassKind::Base { retained: false },
            &mut (),
        );
    }

    pub(super) fn prepare(&mut self, scene: &Scene, scale: f32, size: Size) {
        std::mem::swap(&mut self.batch, &mut self.previous);
        self.batch.model = self.programs.model;
        self.batch.prepare(scene, scale.max(0.001), size);
    }

    pub(super) fn unchanged(&self) -> bool {
        self.batch.reflection_shift == self.previous.reflection_shift
            && bytemuck::cast_slice::<_, u8>(&self.batch.surfaces)
                == bytemuck::cast_slice::<_, u8>(&self.previous.surfaces)
            && bytemuck::cast_slice::<_, u8>(&self.batch.parts)
                == bytemuck::cast_slice::<_, u8>(&self.previous.parts)
    }

    pub(super) fn max_frost(&self) -> f32 {
        self.batch
            .surfaces
            .iter()
            .map(|s| s.optics[2])
            .fold(0., f32::max)
    }

    pub(super) fn surface_bounds(&self) -> impl ExactSizeIterator<Item = [f32; 4]> + '_ {
        self.batch.surfaces.iter().map(|surface| surface.bounds)
    }

    // Only Studio's private intermediate texture may preserve old pixels.
    // Leave the pass open so the caller can draw vector ink in the same pass.
    pub(super) fn encode<'a>(
        &mut self,
        device: &Device,
        queue: &Queue,
        encoder: &'a mut CommandEncoder,
        frame: &Frame<'_>,
        kind: PassKind<'_>,
        trace: &mut impl super::profiling::Trace,
    ) -> Option<RenderPass<'a>> {
        let scale = frame.scale.max(0.001);
        let max_frost = self.max_frost();
        let (retained, tile, patch, overlay, frost, damage) = match kind {
            PassKind::Base { retained } => (retained, None, None, false, &mut self.frost, None),
            PassKind::Upper {
                frost,
                tile,
                patch,
                damage,
            } => (false, tile, patch, true, frost, damage),
        };
        let source = frame.content; // Full-sized even when rendering a tile.
        // Even a clear lens normally needs the downsampled backdrop at its
        // rim. Solid sheets and outline-only overlays never sample it.
        let sharp = self.batch.opaque
            || self.batch.surfaces.is_empty()
            || ((overlay || self.programs.model == OpticalModel::Projected) && max_frost == 0.);
        // viewport.w: +1 sharp only, 0 half-resolution, -1 quarter-resolution.
        let backdrop = match (sharp, frost.scale()) {
            (true, _) => 1.,
            (_, super::BackdropScale::Half) => 0.,
            (_, super::BackdropScale::Quarter) => -1.,
        };
        // The last frosted peer switches the rim filter for the whole pass,
        // including clear lenses outside that peer's damage rectangle.
        let clip = if damage.is_some() {
            damage
        } else if retained
            && !frame.content_changed
            && self
                .last_viewport
                .is_some_and(|v| v[2] == scale && v[3] == backdrop)
        {
            let area = self.batch.damage(&self.previous, frame.size)?;
            // A full pass avoids the load when most of the layer changed.
            (u64::from(area[2]) * u64::from(area[3]) * 4
                < u64::from(frame.size.0) * u64::from(frame.size.1) * 3)
                .then_some(area)
        } else {
            None
        };
        let blurred = if sharp {
            if !overlay {
                frost.release();
            }
            source
        } else {
            let (view, generated) = frost.prepare(
                device,
                encoder,
                frame.content,
                frame.size,
                frame.content_changed,
                super::frost::Filter {
                    max_frost,
                    rays: overlay.then(|| self.batch.ray_bounds()),
                },
            );
            if generated {
                trace.mark(encoder, super::GpuPhase::Blur);
            }
            view
        };
        let ([x, y, ..], (w, h)) =
            tile.map_or(([0; 4], frame.size), |(regions, size)| (regions.area, size));
        let viewport = [
            frame.size.0 as f32,
            frame.size.1 as f32,
            scale,
            backdrop,
            x as f32,
            y as f32,
            w as f32,
            h as f32,
            self.batch.reflection_shift.x,
            self.batch.reflection_shift.y,
            0.,
            0.,
        ];
        if self.last_viewport != Some(viewport) {
            queue.write_buffer(&self.viewport, 0, bytemuck::cast_slice(&viewport));
            self.last_viewport = Some(viewport);
        }
        for (buffer, bytes, previous, label) in [
            (
                &mut self.surfaces,
                bytemuck::cast_slice::<_, u8>(&self.batch.surfaces),
                bytemuck::cast_slice::<_, u8>(&self.previous.surfaces),
                "Glass layers",
            ),
            (
                &mut self.parts,
                bytemuck::cast_slice(&self.batch.parts),
                bytemuck::cast_slice(&self.previous.parts),
                "Glass contours",
            ),
        ] {
            if bytes.len() as u64 > buffer.size() {
                *buffer = storage(device, label, bytes.len().next_power_of_two() as u64);
                self.bindings = None;
            }
            if !bytes.is_empty() && bytes != previous {
                queue.write_buffer(buffer, 0, bytes);
            }
        }
        if self
            .bindings
            .as_ref()
            .is_none_or(|b| &b.source != source || &b.blurred != blurred)
        {
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: Some("Glass Lab light and geometry"),
                layout: &self.programs.glass(sharp).get_bind_group_layout(0),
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
                        resource: BindingResource::TextureView(source),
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
            let backdrop = device.create_bind_group(&BindGroupDescriptor {
                label: Some("Glass Lab opaque source"),
                layout: &self.programs.backdrop.get_bind_group_layout(0),
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: self.viewport.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 3,
                        resource: BindingResource::TextureView(source),
                    },
                ],
            });
            self.bindings = Some(Bindings {
                source: source.clone(),
                blurred: blurred.clone(),
                backdrop,
                group,
            });
        }
        let load = if clip.is_some() || patch.is_some() {
            LoadOp::Load
        } else {
            LoadOp::Clear(Color::BLACK)
        };
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("Glass Lab composite"),
            color_attachments: &[Some(attachment(frame.target, load))],
            ..Default::default()
        });
        if let Some([x, y, w, h]) = clip.or(patch) {
            pass.set_scissor_rect(x, y, w, h);
        }
        let bindings = self.bindings.as_ref().unwrap();
        pass.set_pipeline(&self.programs.backdrop);
        pass.set_bind_group(0, &bindings.backdrop, &[]);
        if let Some((regions, _)) = tile {
            // Only initialize pixels that will be copied back. All peers still
            // sample the same unmodified source, in their original draw order.
            for &[left, top, width, height] in regions.as_slice() {
                pass.set_scissor_rect(left - x, top - y, width, height);
                pass.draw(0..3, 0..1);
            }
            pass.set_scissor_rect(0, 0, regions.area[2], regions.area[3]);
        } else {
            pass.draw(0..3, 0..1);
        }
        trace.in_pass(&mut pass, super::GpuPhase::Copy);
        if patch.is_some() {
            pass.set_scissor_rect(0, 0, frame.size.0, frame.size.1);
        }
        if !self.batch.surfaces.is_empty() {
            pass.set_pipeline(self.programs.glass(sharp));
            pass.set_bind_group(0, &bindings.group, &[]);
            pass.draw(0..4, 0..self.batch.surfaces.len() as u32);
            trace.in_pass(&mut pass, super::GpuPhase::Glass);
        }
        Some(pass)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::optics::{Glass, Rect};

    #[test]
    fn changing_reflection_shift_invalidates_projected_glass_only() {
        let size = (640, 480);
        let mut scene = Scene::new();
        scene.add(
            Glass::new(Rect::new(32., 24., 120., 96.)).material(crate::optics::Material::panel()),
        );
        for model in [
            OpticalModel::Projected,
            OpticalModel::Enhanced,
            OpticalModel::Classic,
        ] {
            let mut original = Batch {
                model,
                ..Batch::default()
            };
            let mut next = Batch {
                model,
                ..Batch::default()
            };
            scene.set_reflection_shift(Vec2::ZERO);
            original.prepare(&scene, 1., size);
            scene.set_reflection_shift(Vec2::new(0.5, -0.75));
            next.prepare(&scene, 1., size);
            assert_eq!(
                next.damage(&original, size).is_some(),
                model == OpticalModel::Projected
            );
            assert_eq!(next.damage(&next, size), None);
            assert_eq!(next.damage(&original, size), original.damage(&next, size));
        }
    }

    #[test]
    fn appearance_invalidates_static_glass_and_skips_diffuse_work_when_solid() {
        let size = (640, 480);
        let mut scene = Scene::new();
        let pane =
            Glass::new(Rect::new(32., 24., 120., 96.)).material(crate::optics::Material::panel());
        scene.add(pane);
        let mut original = Batch::default();
        original.prepare(&scene, 1., size);
        let mut next = Batch::default();
        for reduce_transparency in [true, false] {
            scene.set_appearance(Appearance {
                increase_contrast: true,
                reduce_transparency,
            });
            next.prepare(&scene, 1., size);
            assert!(next.damage(&original, size).is_some());
            assert!(next.parts == original.parts);
            assert_eq!(next.opaque, reduce_transparency);
            assert_eq!(next.surfaces[0].optics[2] == 0., reduce_transparency);
        }
        scene.set_appearance(Appearance::default());
        next.prepare(&scene, 1., size);
        assert_eq!(next.damage(&original, size), None);
    }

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

    #[test]
    fn damage_covers_disappearing_parts_and_skips_identical_frames() {
        let size = (1024, 768);
        let make = |x, model| {
            let mut s = Scene::new();
            s.add(Glass::new(Rect::new(x, 10., 50., 50.)));
            let mut b = Batch {
                model,
                ..Batch::default()
            };
            b.prepare(&s, 1., size);
            b
        };
        // A 10pt drop adds to the bottom only in the projected pass.
        // The extra 1px on each side is the damage guard.
        for (model, margin) in [(OpticalModel::Enhanced, 70), (OpticalModel::Projected, 60)] {
            let old = make(15., model);
            let new = make(180., model);
            assert_eq!(new.damage(&new, size), None);
            assert_eq!(new.damage(&old, size), Some([0, 0, 230 + margin, 130]));
            assert_eq!(
                Batch::default().damage(&old, size),
                Some([0, 0, 65 + margin, 130])
            );
            assert_eq!(old.damage(&new, size), new.damage(&old, size));
        }
    }

    #[test]
    fn projected_shadow_padding_tracks_the_sign_of_the_offset() {
        let mut batch = Batch::default();
        for (offset, opacity, top, bottom) in [
            (25., 0.4, 88., 197.),
            (-25., 0.4, 63., 172.),
            (25., 0., 118., 142.),
        ] {
            let mut scene = Scene::new();
            let mut pane = Glass::new(Rect::new(120., 120., 20., 20.));
            pane.material.shadow = crate::optics::Shadow {
                offset_y: offset,
                blur: 10.,
                opacity,
            };
            scene.add(pane);
            batch.prepare(&scene, 1., (400, 400));
            let [_, y, _, b] = batch.surfaces[0].bounds;
            assert_eq!((y, b), (top, bottom));
        }
    }
}

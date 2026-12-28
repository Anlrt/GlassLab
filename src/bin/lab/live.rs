//! A live texture produced by the demo and consumed by the compositor in
//! the same command encoder. The host owns the animation clock and submission.
use glass_lab::{view::RGBA, wgpu::*};

// Linear RGB in vec4 slots. Keep the order of the fields in live.wgsl.
// Each palette covers the sky, two shadows, three ridges and their accents.
const PALETTES: [[[f32; 4]; 9]; 3] = [
    [
        [0.0025, 0.004, 0.019, 0.],
        [0.017, 0.046, 0.25, 0.],
        [0.34, 0.098, 0.79, 0.],
        [0.014, 0.79, 0.89, 0.],
        [0.94, 0.195, 0.40, 0.],
        [0.62, 1., 1., 0.],
        [0.038, 0.23, 1., 0.],
        [0.036, 0.014, 0.116, 0.],
        [1., 0.72, 0.94, 0.],
    ],
    [
        [0.014, 0.003, 0.029, 0.],
        [0.158, 0.017, 0.14, 0.],
        [0.73, 0.048, 0.172, 0.],
        [1., 0.604, 0.084, 0.],
        [0.98, 0.133, 0.32, 0.],
        [1., 0.895, 0.58, 0.],
        [0.98, 0.136, 0.049, 0.],
        [0.115, 0.012, 0.102, 0.],
        [1., 0.635, 0.413, 0.],
    ],
    [
        [0.001, 0.009, 0.022, 0.],
        [0.003, 0.06, 0.19, 0.],
        [0.015, 0.38, 0.51, 0.],
        [0.053, 0.927, 0.42, 0.],
        [0.029, 0.722, 0.58, 0.],
        [0.686, 1., 0.716, 0.],
        [0.012, 0.35, 0.61, 0.],
        [0.004, 0.052, 0.141, 0.],
        [0.34, 0.934, 1., 0.],
    ],
];
type Uniforms = [[f32; 4]; 11];

struct Frame {
    size: (u32, u32),
    view: TextureView,
    seconds: Option<f32>,
}

pub(super) struct LiveBackdrop {
    pipeline: RenderPipeline,
    params: Buffer,
    group: BindGroup,
    palette: usize,
    frame: Option<Frame>,
}

impl LiveBackdrop {
    pub fn new(device: &Device) -> Self {
        let module = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Live silk"),
            source: ShaderSource::Wgsl(include_str!("live.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("Live silk"),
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
        let params = device.create_buffer(&BufferDescriptor {
            label: Some("Live silk timing"),
            size: size_of::<Uniforms>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("Live silk inputs"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[BindGroupEntry {
                binding: 0,
                resource: params.as_entire_binding(),
            }],
        });
        Self {
            pipeline,
            params,
            group,
            palette: 0,
            frame: None,
        }
    }

    /// Exercise the pipeline before the first interactive frame. Some drivers
    /// defer work until the first draw. Queue ordering is sufficient here.
    pub fn warmed(device: &Device, queue: &Queue) -> Self {
        let mut live = Self::new(device);
        let mut encoder = device.create_command_encoder(&Default::default());
        live.encode(device, queue, &mut encoder, (4, 4), 0.);
        queue.submit([encoder.finish()]);
        live.release_frame();
        live
    }

    /// Free only the size-dependent image. The pipeline and its bindings
    /// remain valid for the lifetime of the parent graphics device.
    pub fn release_frame(&mut self) {
        self.frame = None;
    }

    /// Aurora, sunset and tide. Changing the palette also refreshes a paused scene.
    pub fn set_palette(&mut self, palette: u32) {
        let next = palette as usize % PALETTES.len();
        if self.palette != next {
            self.palette = next;
            if let Some(frame) = &mut self.frame {
                frame.seconds = None;
            }
        }
    }

    pub fn prepare_frame(&mut self, device: &Device, size: (u32, u32)) {
        let (width, height) = (size.0.max(1), size.1.max(1));
        if self
            .frame
            .as_ref()
            .is_none_or(|f| f.size != (width, height))
        {
            let image = device.create_texture(&TextureDescriptor {
                label: Some("Live silk source"),
                size: Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: RGBA,
                usage: TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            self.frame = Some(Frame {
                size: (width, height),
                view: image.create_view(&Default::default()),
                seconds: None,
            });
        }
    }

    pub fn encode(
        &mut self,
        device: &Device,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        size: (u32, u32),
        time: f32,
    ) -> &TextureView {
        self.encode_frame(device, queue, encoder, size, time).0
    }

    /// Record at most once per submission. The boolean tells the compositor
    /// whether we produced new pixels, including after a trim or resize.
    pub fn encode_frame(
        &mut self,
        device: &Device,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        size: (u32, u32),
        time: f32,
    ) -> (&TextureView, bool) {
        self.prepare_frame(device, size);
        let frame = self.frame.as_mut().unwrap();
        let (width, height) = frame.size;
        let seconds = if time.is_finite() {
            time.rem_euclid(48.)
        } else {
            0.
        };
        if frame.seconds == Some(seconds) {
            return (&frame.view, false);
        }

        // All oscillations are integer harmonics of a common clock. Keep
        // phase bounded and compute the shared sinusoids once on the CPU.
        let phase = seconds * (std::f32::consts::TAU / 48.);
        let (s, c) = phase.sin_cos();
        let (w, h) = (width as f32, height as f32);
        let mut data = Uniforms::default();
        data[0] = [1. / w, 1. / h, (w / h).clamp(1.0, 2.45), phase];
        data[1] = [s, c, 2. * s * c, c * c - s * s];
        data[2..].copy_from_slice(&PALETTES[self.palette]);
        queue.write_buffer(&self.params, 0, bytemuck::cast_slice(&data));
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("Paint live silk"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &frame.view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(Color::BLACK),
                    store: StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.draw(0..3, 0..1);
        frame.seconds = Some(seconds);
        (&frame.view, true)
    }
}

#[test]
#[ignore = "requires a graphics adapter"]
fn paused_live_source_refreshes_after_palette_change_resize_and_trim() -> std::io::Result<()> {
    use glass_lab::view;
    let gpu = view::Gpu::new(&view::instance(), None)?;
    let (device, queue) = (&gpu.device, &gpu.queue);
    let mut live = LiveBackdrop::warmed(device, queue);
    assert!(live.frame.is_none());
    let draw = |live: &mut LiveBackdrop, size| {
        let mut encoder = device.create_command_encoder(&Default::default());
        let (_, changed) = live.encode_frame(device, queue, &mut encoder, size, 0.);
        queue.submit([encoder.finish()]);
        changed
    };
    assert!(draw(&mut live, (81, 47)));
    assert!(!draw(&mut live, (81, 47)));
    live.set_palette(1);
    assert!(draw(&mut live, (81, 47)));
    live.set_palette(1);
    assert!(!draw(&mut live, (81, 47)));
    assert!(draw(&mut live, (80, 48)));
    live.release_frame();
    assert!(live.frame.is_none());
    assert!(draw(&mut live, (80, 48)));
    Ok(())
}

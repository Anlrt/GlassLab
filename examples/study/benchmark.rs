//! Paired, full-redraw GPU timings. Each model sees the same drawing at
//! each tick. The clock excludes simulation, readback, presentation and setup.
use super::{
    Capture, Composition, Drawing, Glass, Gpu, Material, Rect, Size, Studio, Study, motion, view,
};
use glass_lab::{view::OpticalModel, wgpu::*};
use std::{
    io::{self, Write},
    path::Path,
    time::Duration,
};

const MODELS: &[OpticalModel] = &[
    OpticalModel::Enhanced,
    OpticalModel::Study,
    OpticalModel::Projected,
];
const SAMPLES: usize = 48;
const SLOTS: u32 = (2 * MODELS.len() * SAMPLES) as u32;

fn fused_grid(canvas: &mut Composition, size: Size, t: f32) -> &Drawing {
    canvas.reset(size, size.0 as f32 / 1920.);
    let mut root = canvas.root();
    let mut material = Material::clear();
    material.shadow.blur = 13.;
    material.shadow.offset_y = 9.;
    // Each pair independently crosses the join threshold.
    for i in 0..40 {
        let x = 120. + (i % 8) as f32 * 240.;
        let y = 108. + (i / 8) as f32 * 216.;
        let dx = 52. + 6. * (t + i as f32).sin();
        root.fuse(
            44.,
            0,
            [-dx, dx].map(|offset| {
                Glass::new(Rect::new(x + offset - 46., y - 46., 92., 92.)).material(material)
            }),
        );
    }
    canvas.drawing()
}

fn summary(values: &mut [f64]) -> (f64, f64) {
    values.sort_unstable_by(f64::total_cmp);
    let n = values.len();
    let median = (values[(n - 1) / 2] + values[n / 2]) * 0.5;
    (median, values[(n * 95).div_ceil(100) - 1])
}

pub(super) fn run(path: &Path) -> io::Result<()> {
    let gpu = Gpu::for_profiling(&view::instance())?;
    let device = &gpu.device;
    let period = f64::from(gpu.queue.get_timestamp_period());
    let adapter = gpu.adapter.get_info().name.replace('"', "\"\"");
    let mut file = std::fs::File::create(path)?;
    writeln!(
        file,
        "adapter,backend,width,height,scene,model,samples,median_gpu_ms,p95_gpu_ms"
    )?;
    if !device
        .features()
        .contains(Features::TIMESTAMP_QUERY_INSIDE_ENCODERS)
        || !period.is_finite()
        || period <= 0.
    {
        return writeln!(
            file,
            "\"{adapter}\",{},,,timestamps-unavailable,,0,,",
            gpu.name
        );
    }
    let mut studio = Studio::new(device, view::RGBA);
    let queries = device.create_query_set(&QuerySetDescriptor {
        label: Some("Optics comparison"),
        ty: QueryType::Timestamp,
        count: SLOTS,
    });
    let buffer = |usage| {
        device.create_buffer(&BufferDescriptor {
            label: None,
            size: u64::from(SLOTS) * 8,
            usage,
            mapped_at_creation: false,
        })
    };
    let resolve = buffer(BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC);
    let read = buffer(BufferUsages::MAP_READ | BufferUsages::COPY_DST);
    for size @ (w, h) in [(1920, 1080), (3840, 2160)] {
        let target = Capture::new(&gpu, size);
        for case in ["still", "motion", "fusion-40"] {
            let mut scene = Study::default();
            if case == "motion" {
                scene.play();
            }
            let mut tick = 0;
            // Warm up both pipelines and all attachments at this resolution.
            // Sample the entire ten-second animation on its original 60 Hz timeline.
            let warm = MODELS.len() * 4;
            for step in 0..warm + SAMPLES {
                let sample = step.saturating_sub(warm);
                let frame = match case {
                    "motion" => {
                        while tick < sample * motion::FRAMES / SAMPLES {
                            scene.step(1. / 60.);
                            tick += 1;
                        }
                        scene.frame(size)
                    }
                    "fusion-40" => fused_grid(
                        &mut scene.canvas,
                        size,
                        std::f32::consts::TAU * sample as f32 / SAMPLES as f32,
                    ),
                    _ => scene.frame(size),
                };
                // Rotate order to balance first/last positions. Switching the
                // optical model invalidates retained stages without reallocating
                // targets. Classic serves only as a cache barrier on repeats.
                for pos in 0..MODELS.len() {
                    let slot = (pos + step) % MODELS.len();
                    let model = MODELS[slot];
                    if studio.optical_model() == model {
                        studio.set_optical_model(OpticalModel::Classic);
                    }
                    studio.set_optical_model(model);
                    if step < warm {
                        studio.draw(&gpu, target.target(), frame);
                        continue;
                    }
                    let index = (2 * (sample * MODELS.len() + slot)) as u32;
                    let mut encoder = device.create_command_encoder(&Default::default());
                    encoder.write_timestamp(&queries, index);
                    studio.encode(&gpu, &mut encoder, target.target(), frame);
                    encoder.write_timestamp(&queries, index + 1);
                    gpu.queue.submit([encoder.finish()]);
                }
            }
            let mut encoder = device.create_command_encoder(&Default::default());
            encoder.resolve_query_set(&queries, 0..SLOTS, &resolve, 0);
            encoder.copy_buffer_to_buffer(&resolve, 0, &read, 0, read.size());
            gpu.queue.submit([encoder.finish()]);
            read.map_async(MapMode::Read, .., |_| {});
            device
                .poll(PollType::Wait {
                    submission_index: None,
                    timeout: Some(Duration::from_secs(15)),
                })
                .map_err(io::Error::other)?;
            let mut values = MODELS
                .iter()
                .map(|_| Vec::with_capacity(SAMPLES))
                .collect::<Vec<_>>();
            {
                let data = read.get_mapped_range(..).map_err(io::Error::other)?;
                for row in data.as_chunks::<{ MODELS.len() * 16 }>().0 {
                    let intervals = row.as_chunks::<16>().0.iter().map(|pair| {
                        let (a, b) = pair.split_at(8);
                        let start = u64::from_ne_bytes(a.try_into().unwrap());
                        let end = u64::from_ne_bytes(b.try_into().unwrap());
                        end.saturating_sub(start)
                    });
                    // Discard the whole comparison if any one clock is invalid.
                    if intervals.clone().any(|ticks| ticks == 0) {
                        continue;
                    }
                    for (samples, ticks) in values.iter_mut().zip(intervals) {
                        samples.push(ticks as f64 * period * 1e-6);
                    }
                }
            }
            read.unmap();
            for (model, mut times) in MODELS.iter().zip(values) {
                if times.is_empty() {
                    return Err(io::Error::other("No valid GPU timestamp pairs"));
                }
                let (median, p95) = summary(&mut times);
                writeln!(
                    file,
                    "\"{adapter}\",{},{w},{h},{case},{model:?},{},{median:.6},{p95:.6}",
                    gpu.name,
                    times.len()
                )?;
            }
        }
    }
    Ok(())
}

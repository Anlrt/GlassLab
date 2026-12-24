//! GPU-only timings. A separate run keeps instrumentation out of the CPU benchmark.
use super::{Capture, Gpu, Hit, Lab, Studio, Vec2};
use glass_lab::wgpu::*;
use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;

const FRAMES: u32 = 32;
const QUERIES: u32 = 2 * FRAMES;
const BYTES: u64 = QUERIES as u64 * 8;

pub(super) fn profile(
    gpu: &Gpu,
    stage: &mut Studio,
    out: &Path,
    report: &mut impl Write,
) -> io::Result<()> {
    let device = &gpu.device;
    let period = f64::from(gpu.queue.get_timestamp_period());
    if !device
        .features()
        .contains(Features::TIMESTAMP_QUERY_INSIDE_ENCODERS)
        || !period.is_finite()
        || period <= 0.
    {
        return writeln!(report, "GPU timestamps unavailable. Skipped gpu.csv.");
    }
    let timer = device.create_query_set(&QuerySetDescriptor {
        label: Some("Glass Lab frame boundaries"),
        ty: QueryType::Timestamp,
        count: QUERIES,
    });
    let buffer = |label, usage| {
        device.create_buffer(&BufferDescriptor {
            label: Some(label),
            size: BYTES,
            usage,
            mapped_at_creation: false,
        })
    };
    let resolve = buffer(
        "Timestamp results",
        BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC,
    );
    let read = buffer(
        "Timestamp readback",
        BufferUsages::MAP_READ | BufferUsages::COPY_DST,
    );
    let mut csv = std::fs::File::create(out.join("gpu.csv"))?;
    writeln!(
        csv,
        "backend,width,height,scene,samples,median_gpu_ms,p95_gpu_ms,max_gpu_ms"
    )?;
    for size @ (w, h) in [(1920, 1080), (3840, 2160)] {
        let target = Capture::new(gpu, size);
        for (index, label) in [
            "lens",
            "merge",
            "menu",
            "switch",
            "local-motion",
            "foreground",
        ]
        .iter()
        .enumerate()
        {
            let mut lab = Lab::new(size);
            if index < 4 {
                lab.activate(Hit::Tab(index));
                lab.activate(Hit::Auto);
            }
            // Settle layout and ensure all samples use an already warm backdrop.
            for _ in 0..60 {
                lab.update(1. / 120.);
            }
            for _ in 0..6 {
                lab.update(1. / 120.);
                stage.draw(gpu, target.target(), &lab.draw(&gpu.name));
            }
            for i in 0..FRAMES {
                if index == 4 {
                    lab.aim(lab.layout.center + Vec2::from_angle(i as f32 * 0.1) * 90.);
                } else if index == 5 {
                    lab.fps = 100 + i;
                }
                lab.update(1. / 120.);
                let mut encoder = device.create_command_encoder(&Default::default());
                encoder.write_timestamp(&timer, 2 * i);
                stage.encode(gpu, &mut encoder, target.target(), &lab.draw(&gpu.name));
                encoder.write_timestamp(&timer, 2 * i + 1);
                if i == FRAMES - 1 {
                    encoder.resolve_query_set(&timer, 0..QUERIES, &resolve, 0);
                    encoder.copy_buffer_to_buffer(&resolve, 0, &read, 0, BYTES);
                }
                gpu.queue.submit([encoder.finish()]);
            }
            read.map_async(MapMode::Read, .., |_| {});
            device
                .poll(PollType::Wait {
                    submission_index: None,
                    timeout: Some(Duration::from_secs(10)),
                })
                .map_err(io::Error::other)?;
            let mut times = Vec::with_capacity(FRAMES as usize);
            {
                let bytes = read.get_mapped_range(..).map_err(io::Error::other)?;
                for pair in bytes.as_chunks::<16>().0 {
                    let start = u64::from_ne_bytes(pair[..8].try_into().unwrap());
                    let end = u64::from_ne_bytes(pair[8..].try_into().unwrap());
                    if end > start {
                        times.push((end - start) as f64 * period / 1e6);
                    }
                }
            }
            read.unmap();
            let n = times.len();
            if n == 0 {
                writeln!(csv, "{},{w},{h},{label},0,,,", gpu.name)?;
                continue;
            }
            times.sort_unstable_by(f64::total_cmp);
            let median = (times[(n - 1) / 2] + times[n / 2]) * 0.5;
            let p95 = times[(95 * n).div_ceil(100) - 1];
            writeln!(
                csv,
                "{},{w},{h},{label},{n},{median:.6},{p95:.6},{:.6}",
                gpu.name,
                times[n - 1]
            )?;
        }
    }
    writeln!(
        report,
        "gpu.csv uses device timestamps around each offscreen frame, {FRAMES} samples after warmup.\n\
        local-motion moves the lens under fixed light. foreground changes only text.\n\
        Values exclude CPU work, Present and display synchronization. Invalid timestamp pairs are omitted."
    )
}

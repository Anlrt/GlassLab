//! Replay identical input separately for frame timings and intrusive phase markers.
//! The real window sleeps when idle. Static here means deliberately forced draws.
use super::{Action, Capture, Gpu, KeyCode, Panel, Size, Studio, view};
use glass_lab::{
    view::{GpuPhase, OpticalModel},
    wgpu::*,
};
use std::{
    io::{self, Write},
    path::Path,
};

const HZ: usize = 120;
// Two base planes and a raised lens. See Studio::encode_profiled_scoped.
const SLOTS: u32 = (HZ * (2 + 5 * 3)) as u32;

#[derive(Clone, Copy)]
enum Scenario {
    Opening,
    Closing,
    Tap,
    Volume,
    Static,
}

impl Scenario {
    fn name(self) -> &'static str {
        match self {
            Self::Opening => "opening",
            Self::Closing => "closing",
            Self::Tap => "tab-8hz",
            Self::Volume => "volume-drag",
            Self::Static => "forced-static",
        }
    }

    fn frames(self) -> usize {
        if matches!(self, Self::Opening) {
            HZ / 2
        } else {
            HZ
        }
    }

    fn advance(self, panel: &mut Panel, i: usize) {
        match self {
            Self::Opening | Self::Closing if i == 0 => {
                panel.key(KeyCode::Tab, false);
            }
            Self::Tap if i.is_multiple_of(HZ / 8) => {
                panel.key(KeyCode::Tab, false);
            }
            Self::Volume => {
                let t = std::f32::consts::TAU * i as f32 / HZ as f32;
                let pos = panel.layout().point(Action::Sound, 0.5 + 0.4 * t.sin());
                if i == 0 {
                    panel.press(pos);
                } else {
                    panel.pointer(Some(pos));
                }
            }
            _ => {}
        }
        panel.step(1. / HZ as f32);
    }

    fn start(self, size: Size) -> Panel {
        let mut panel = Panel::default();
        panel.resize(size);
        if matches!(self, Self::Volume | Self::Static | Self::Closing) {
            panel.state.open.snap(1.);
        }
        panel
    }
}

// These are device allocator snapshots, not total VRAM usage. Report missing
// data explicitly on drivers where memory suballocation is disabled.
fn allocations(gpu: &Gpu) -> String {
    gpu.wait();
    gpu.device.generate_allocator_report().map_or_else(
        || "NA,NA,NA".to_string(),
        |r| {
            format!(
                "{},{},{}",
                r.allocations.len(),
                r.total_allocated_bytes,
                r.total_reserved_bytes
            )
        },
    )
}

struct Timer {
    queries: QuerySet,
    resolve: Buffer,
    read: Buffer,
    tick_ms: f64,
}

impl Timer {
    fn new(gpu: &Gpu) -> io::Result<Self> {
        let device = &gpu.device;
        let tick_ms = f64::from(gpu.queue.get_timestamp_period()) * 1e-6;
        if !device
            .features()
            .contains(Features::TIMESTAMP_QUERY_INSIDE_ENCODERS)
            || !tick_ms.is_finite()
            || tick_ms <= 0.
        {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "GPU encoder timestamps unavailable",
            ));
        }
        let queries = device.create_query_set(&QuerySetDescriptor {
            label: Some("Control Panel timings"),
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
        Ok(Self {
            queries,
            resolve: buffer(BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC),
            read: buffer(BufferUsages::COPY_DST | BufferUsages::MAP_READ),
            tick_ms,
        })
    }

    fn ticks(&self, gpu: &Gpu, count: u32) -> io::Result<Vec<u64>> {
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.resolve_query_set(&self.queries, 0..count, &self.resolve, 0);
        let bytes = u64::from(count) * 8;
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &self.read, 0, bytes);
        gpu.queue.submit([encoder.finish()]);
        self.read.map_async(MapMode::Read, 0..bytes, |_| {});
        gpu.wait();
        let ticks = self
            .read
            .get_mapped_range(0..bytes)
            .map_err(io::Error::other)?
            .as_chunks::<8>()
            .0
            .iter()
            .map(|b| u64::from_ne_bytes(*b))
            .collect();
        self.read.unmap();
        Ok(ticks)
    }
}

/// Run every intervening frame so the samples also test retained surfaces.
/// Include a non-integral scale and an odd-sized downsample chain.
pub(super) fn samples(folder: &Path) -> io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, view::RGBA);
    studio.set_optical_model(OpticalModel::Projected);
    for size @ (w, h) in [(1279, 719), (1920, 1080), (3840, 2160)] {
        let output = Capture::new(&gpu, size);
        for (case, frames) in [
            (Scenario::Tap, &[0, 7, 15, 26, 44, 119][..]),
            (Scenario::Closing, &[22, 38, 119][..]),
            (Scenario::Volume, &[0, 24, 83][..]),
        ] {
            let mut panel = case.start(size);
            for i in 0..case.frames() {
                case.advance(&mut panel, i);
                studio.draw(&gpu, output.target(), panel.frame(size));
                if frames.contains(&i) {
                    let name = format!("{w}x{h}-{}-{i:03}.png", case.name());
                    output.save(&gpu, folder.join(name))?;
                }
            }
        }
    }
    Ok(())
}

pub(super) fn run(path: &Path) -> io::Result<()> {
    let gpu = Gpu::for_profiling(&view::instance())?;
    let timer = Timer::new(&gpu)?;
    let adapter = gpu.adapter.get_info().name.replace('"', "\"\"");
    let split = gpu
        .device
        .features()
        .contains(Features::TIMESTAMP_QUERY_INSIDE_PASSES);
    let mut file = std::fs::File::create(path)?;
    writeln!(
        file,
        concat!(
            "adapter,backend,width,height,scene,samples,median_gpu_ms,p95_gpu_ms,",
            "mean_background_ms,mean_blur_ms,mean_copy_ms,mean_glass_ms,mean_ink_ms,mean_composite_ms,",
            "mean_blur_builds,mean_rendered_stages,",
            "warm_allocations,warm_allocated_bytes,warm_reserved_bytes,",
            "timed_allocations,timed_allocated_bytes,timed_reserved_bytes,",
            "traced_allocations,traced_allocated_bytes,traced_reserved_bytes"
        )
    )?;
    let mut studio = Studio::new(&gpu.device, view::RGBA);
    studio.set_optical_model(OpticalModel::Projected);
    for size @ (w, h) in [(1920, 1080), (3840, 2160)] {
        let output = Capture::new(&gpu, size);
        let target = output.target();
        for case in [
            Scenario::Opening,
            Scenario::Closing,
            Scenario::Tap,
            Scenario::Volume,
            Scenario::Static,
        ] {
            let count = case.frames();
            let mut panel = case.start(size);
            for i in 0..count {
                case.advance(&mut panel, i);
                studio.draw(&gpu, target, panel.frame(size));
            }
            let warm = allocations(&gpu);

            let mut panel = case.start(size);
            for i in 0..count {
                case.advance(&mut panel, i);
                let frame = panel.frame(size);
                let mut encoder = gpu.device.create_command_encoder(&Default::default());
                let index = 2 * i as u32;
                encoder.write_timestamp(&timer.queries, index);
                studio.encode(&gpu, &mut encoder, target, frame);
                encoder.write_timestamp(&timer.queries, index + 1);
                gpu.queue.submit([encoder.finish()]);
            }
            let raw = timer.ticks(&gpu, 2 * count as u32)?;
            let timed = allocations(&gpu);
            let mut ms: Vec<_> = raw
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&[a, b]| b.saturating_sub(a) as f64 * timer.tick_ms)
                .collect();
            if ms.contains(&0.) {
                return Err(io::Error::other("Invalid Control Panel timestamp pair"));
            }
            ms.sort_unstable_by(f64::total_cmp);
            let median = (ms[(count - 1) / 2] + ms[count / 2]) * 0.5;
            let p95 = ms[(95 * count).div_ceil(100) - 1];

            // Pack only actual markers. Each Start skips the gap between submissions.
            let mut panel = case.start(size);
            let mut labels = Vec::new();
            for i in 0..count {
                case.advance(&mut panel, i);
                let mut encoder = gpu.device.create_command_encoder(&Default::default());
                labels.extend(studio.encode_profiled_scoped(
                    &gpu,
                    &mut encoder,
                    target,
                    panel.frame(size),
                    &timer.queries,
                    labels.len() as u32,
                )?);
                gpu.queue.submit([encoder.finish()]);
            }
            let ticks = timer.ticks(&gpu, labels.len() as u32)?;
            let traced = allocations(&gpu);
            let mut totals = [0_f64; 6];
            let mut blur = 0;
            let mut stages = 0;
            for (pair, (phase, _)) in ticks.windows(2).zip(&labels[1..]) {
                let index = match phase {
                    GpuPhase::Start => continue,
                    GpuPhase::Background => 0,
                    GpuPhase::Blur => {
                        blur += 1;
                        1
                    }
                    GpuPhase::Copy => 2,
                    GpuPhase::Glass => 3,
                    GpuPhase::Ink => {
                        stages += 1;
                        4
                    }
                    GpuPhase::Composite => 5,
                };
                let delta = pair[1]
                    .checked_sub(pair[0])
                    .ok_or_else(|| io::Error::other("Invalid Control Panel phase timestamp"))?;
                totals[index] += delta as f64 * timer.tick_ms / count as f64;
            }
            let [wall, frost, copy, glass, ink, combined] = totals;
            let stages = if split {
                format!(
                    "{copy:.6},{glass:.6},{ink:.6},NA,{:.4},{:.4}",
                    blur as f64 / count as f64,
                    stages as f64 / count as f64
                )
            } else {
                format!(
                    "NA,NA,NA,{combined:.6},{:.4},NA",
                    blur as f64 / count as f64
                )
            };
            writeln!(
                file,
                "\"{adapter}\",{},{w},{h},{},{count},{median:.6},{p95:.6},{wall:.6},{frost:.6},{stages},{warm},{timed},{traced}",
                gpu.name,
                case.name()
            )?;
        }
    }
    Ok(())
}

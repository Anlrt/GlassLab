//! GPU-only timings. A separate run keeps instrumentation out of the CPU benchmark.
use super::{BENCHMARKS, Capture, Gpu, Hit, Lab, Studio, Vec2, prepare_scene};
use glass_lab::{
    view::{GpuPhase, OpticalModel},
    wgpu::*,
};
use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;

const FRAMES: u32 = 32;
const QUERIES: u32 = 2 * FRAMES;
// Includes headroom for six optical planes and one wallpaper refresh per frame.
const SLOTS: u32 = 32 * FRAMES;

struct Recorder {
    timer: QuerySet,
    resolve: Buffer,
    read: Buffer,
}

impl Recorder {
    fn resolve(&self, encoder: &mut CommandEncoder, count: u32) {
        encoder.resolve_query_set(&self.timer, 0..count, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &self.read, 0, u64::from(count) * 8);
    }

    fn ticks(&self, device: &Device, count: u32) -> io::Result<Vec<u64>> {
        let range = ..u64::from(count) * 8;
        self.read.map_async(MapMode::Read, range, |_| {});
        device
            .poll(PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(10)),
            })
            .map_err(io::Error::other)?;
        let ticks = self
            .read
            .get_mapped_range(range)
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

pub(super) fn percentiles(times: &mut [f64]) -> (f64, f64) {
    times.sort_unstable_by(f64::total_cmp);
    let n = times.len();
    (
        (times[(n - 1) / 2] + times[n / 2]) * 0.5,
        times[(95 * n).div_ceil(100) - 1],
    )
}

pub(super) fn profile(
    gpu: &Gpu,
    stage: &mut Studio,
    out: &Path,
    report: &mut impl Write,
) -> io::Result<()> {
    let device = &gpu.device;
    let period = f64::from(gpu.queue.get_timestamp_period());
    let mut passes = std::fs::File::create(out.join("passes.csv"))?;
    writeln!(
        passes,
        "backend,width,height,scene,phase,samples,active_frames,median_gpu_ms,p95_gpu_ms,max_gpu_ms,optics"
    )?;
    // Reset all three reports even if a different adapter previously wrote
    // samples to this directory and the current one cannot time commands.
    let mut csv = std::fs::File::create(out.join("gpu.csv"))?;
    writeln!(
        csv,
        "backend,width,height,scene,samples,median_gpu_ms,p95_gpu_ms,max_gpu_ms,optics"
    )?;
    let mut comparison = std::fs::File::create(out.join("optics.csv"))?;
    writeln!(
        comparison,
        "backend,width,height,scene,classic_samples,classic_median_ms,classic_p95_ms,enhanced_samples,enhanced_median_ms,enhanced_p95_ms,projected_samples,projected_median_ms,projected_p95_ms"
    )?;
    if !device
        .features()
        .contains(Features::TIMESTAMP_QUERY_INSIDE_ENCODERS)
        || !period.is_finite()
        || period <= 0.
    {
        return writeln!(
            report,
            "GPU timestamps unavailable. No samples in gpu.csv, optics.csv or passes.csv."
        );
    }
    let timer = device.create_query_set(&QuerySetDescriptor {
        label: Some("Glass Lab frame boundaries"),
        ty: QueryType::Timestamp,
        count: SLOTS,
    });
    let buffer = |label, usage| {
        device.create_buffer(&BufferDescriptor {
            label: Some(label),
            size: u64::from(SLOTS) * 8,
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
    let recorder = Recorder {
        timer,
        resolve,
        read,
    };
    let current = stage.optical_model();
    for size @ (w, h) in [(1920, 1080), (3840, 2160)] {
        let target = Capture::new(gpu, size);
        for (order, (scene, label, ticks)) in BENCHMARKS
            .into_iter()
            .chain([(0, "local-motion", 0), (0, "foreground", 0)])
            .enumerate()
        {
            let models = [
                OpticalModel::Classic,
                OpticalModel::Enhanced,
                OpticalModel::Projected,
            ];
            let mut results = [(0, None); 3];
            // Alternate order. Each model starts at exactly the same simulation
            // tick and samples the same geometry after six untimed draws.
            for i in 0..models.len() {
                let slot = (order + i) % models.len();
                let model = models[slot];
                stage.set_optical_model(model);
                let mut lab = Lab::new(size);
                // Keep the model label constant so only the fragment program changes.
                lab.optical_model = OpticalModel::Enhanced;
                if !matches!(label, "local-motion" | "foreground") {
                    lab.activate(Hit::Auto);
                }
                // Settle layout and ensure all samples use an already warm backdrop.
                prepare_scene(&mut lab, scene, ticks.max(60));
                for _ in 0..6 {
                    lab.update(1. / 120.);
                    stage.draw(gpu, target.target(), &lab.draw(&gpu.name));
                }
                for i in 0..FRAMES {
                    if label == "local-motion" {
                        lab.aim(lab.layout.center + Vec2::from_angle(i as f32 * 0.1) * 90.);
                    } else if label == "foreground" {
                        lab.fps = 100 + i;
                    }
                    lab.update(1. / 120.);
                    let mut encoder = device.create_command_encoder(&Default::default());
                    encoder.write_timestamp(&recorder.timer, 2 * i);
                    stage.encode(gpu, &mut encoder, target.target(), &lab.draw(&gpu.name));
                    encoder.write_timestamp(&recorder.timer, 2 * i + 1);
                    if i == FRAMES - 1 {
                        recorder.resolve(&mut encoder, QUERIES);
                    }
                    gpu.queue.submit([encoder.finish()]);
                }
                let mut times: Vec<_> = recorder
                    .ticks(device, QUERIES)?
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .filter(|[start, end]| end > start)
                    .map(|[start, end]| (end - start) as f64 * period / 1e6)
                    .collect();
                let n = times.len();
                if n == 0 {
                    if model == current {
                        writeln!(csv, "{},{w},{h},{label},0,,,,{model:?}", gpu.name)?;
                    }
                    continue;
                }
                let (median, p95) = percentiles(&mut times);
                results[slot] = (n, Some((median, p95)));
                if model == current {
                    writeln!(
                        csv,
                        "{},{w},{h},{label},{n},{median:.6},{p95:.6},{:.6},{model:?}",
                        gpu.name,
                        times[n - 1]
                    )?;
                }
            }
            write!(comparison, "{},{w},{h},{label}", gpu.name)?;
            for (n, result) in results {
                if let Some((median, p95)) = result {
                    write!(comparison, ",{n},{median:.6},{p95:.6}")?;
                } else {
                    write!(comparison, ",0,,")?;
                }
            }
            writeln!(comparison)?;
        }
    }
    stage.set_optical_model(current);
    recorder.profile_passes(gpu, stage, &mut passes, report)?;
    writeln!(
        report,
        "optics.csv compares Classic, Enhanced and Projected on the same drawings with GPU timestamps."
    )?;
    writeln!(
        report,
        "gpu.csv uses device timestamps around each offscreen frame, {FRAMES} samples after warmup.\n\
        local-motion moves the lens under fixed light. foreground changes only text.\n\
        Values exclude CPU work, Present and display synchronization. Invalid timestamp pairs are omitted."
    )
}

struct Interval {
    phase: GpuPhase,
    in_pass: bool,
    ticks: u64,
}

fn intervals(marks: &[(GpuPhase, bool)], ticks: &[u64]) -> Option<Vec<Interval>> {
    if marks.len() != ticks.len()
        || marks.first() != Some(&(GpuPhase::Start, false))
        || !ticks.is_sorted()
        || ticks.last() == ticks.first()
    {
        return None;
    }
    let mut result = Vec::with_capacity(marks.len());
    result.push(Interval {
        phase: GpuPhase::Start,
        in_pass: false,
        ticks: ticks.last()? - ticks.first()?,
    });
    result.extend(
        marks[1..]
            .iter()
            .zip(ticks.windows(2))
            .map(|(&(phase, in_pass), pair)| Interval {
                phase,
                in_pass,
                ticks: pair[1] - pair[0],
            }),
    );
    Some(result)
}

// Aggregate actual intervals per frame before computing percentiles. A cache
// hit has no interval, unlike a measured draw taking zero timestamp ticks.
fn phase_cost(frame: &[Interval], phase: GpuPhase, in_pass: Option<bool>) -> Option<u64> {
    frame
        .iter()
        .filter(|i| i.phase == phase && in_pass.is_none_or(|scope| i.in_pass == scope))
        .map(|i| i.ticks)
        .reduce(|a, b| a + b)
}

impl Recorder {
    fn profile_passes(
        &self,
        gpu: &Gpu,
        stage: &mut Studio,
        csv: &mut impl Write,
        report: &mut impl Write,
    ) -> io::Result<()> {
        use GpuPhase::*;
        let split = gpu
            .device
            .features()
            .contains(Features::TIMESTAMP_QUERY_INSIDE_PASSES);
        let model = stage.optical_model();
        let to_ms = f64::from(gpu.queue.get_timestamp_period()) / 1e6;
        let mut phases = vec![
            (Start, "frame", None),
            (Background, "background", None),
            (Blur, "blur", None),
        ];
        if split {
            phases.extend([
                (Copy, "copy", None),
                (Glass, "glass", None),
                (Ink, "ink", None),
                (Copy, "backdrop-draw", Some(true)),
                (Copy, "tile-copy", Some(false)),
            ]);
            writeln!(
                report,
                "In passes.csv, copy includes backdrop-draw and tile-copy. Tile transfers include preceding render pass completion. Do not add these detail rows to copy or sum their percentiles."
            )?;
        } else {
            phases.push((Composite, "composite", None));
            writeln!(
                report,
                "In-pass timestamps unavailable. Composite includes backdrop, glass, tile copies and ink."
            )?;
        }
        writeln!(
            report,
            "passes.csv records a separate instrumented run of {FRAMES} frames per scene with {model:?} optics.\n\
            Times sum a phase across all layers of one frame before computing percentiles. Cached work contributes zero.\n\
            active_frames counts frames that issued the phase. Frame totals include timestamp and pass overhead.\n\
            Background is wallpaper generation. Copy includes backdrop draws and tile copies. Ink includes labels, flat controls and pass completion.\n\
            menu-focus moves the selection, menu-motion moves the panel, menu-morph opens the menu, menu-wallpaper regenerates the backdrop."
        )?;
        for size @ (w, h) in [(1920, 1080), (3840, 2160)] {
            let target = Capture::new(gpu, size);
            for (scene, label, ticks) in [
                (2, "menu-focus", 240),
                (2, "menu-motion", 240),
                (2, "menu-morph", 240),
                (2, "menu-wallpaper", 240),
                (4, "quick-settings", 90),
                (4, "mixer", 540),
            ] {
                let mut app = Lab::new(size);
                app.optical_model = model;
                if scene == 4 {
                    app.activate(Hit::Auto);
                }
                prepare_scene(&mut app, scene, ticks);
                if label == "menu-morph" {
                    app.activate(Hit::Menu);
                    for _ in 0..180 {
                        app.update(1. / 120.);
                    }
                }
                for _ in 0..6 {
                    app.update(1. / 120.);
                    stage.draw(gpu, target.target(), &app.draw(&gpu.name));
                }
                let mut samples = Vec::new();
                let mut n = 0;
                for i in 0..FRAMES {
                    match label {
                        "menu-focus" if i % 16 == 0 => app.command(crate::pad::Action::Down),
                        "menu-motion" => app
                            .move_menu(app.layout.center + Vec2::from_angle(i as f32 * 0.11) * 90.),
                        "menu-wallpaper" => app.activate(Hit::Wallpaper),
                        "menu-morph" if i == 0 => app.activate(Hit::Menu),
                        _ => {}
                    }
                    app.update(1. / 120.);
                    let mut encoder = gpu.device.create_command_encoder(&Default::default());
                    let marks = stage.encode_profiled_scoped(
                        gpu,
                        &mut encoder,
                        target.target(),
                        &app.draw(&gpu.name),
                        &self.timer,
                        n,
                    )?;
                    n += marks.len() as u32;
                    samples.push(marks);
                    if i == FRAMES - 1 {
                        self.resolve(&mut encoder, n);
                    }
                    gpu.queue.submit([encoder.finish()]);
                }
                let ticks = self.ticks(&gpu.device, n)?;
                let mut remaining = ticks.as_slice();
                let frames: Vec<_> = samples
                    .iter()
                    .filter_map(|marks| {
                        let (span, rest) = remaining.split_at(marks.len());
                        remaining = rest;
                        intervals(marks, span)
                    })
                    .collect();
                let mut ranked = Vec::new();
                for &(phase, name, in_pass) in &phases {
                    let mut active = 0;
                    let mut times: Vec<_> = frames
                        .iter()
                        .map(|frame| {
                            let cost = phase_cost(frame, phase, in_pass);
                            active += usize::from(cost.is_some());
                            cost.unwrap_or(0) as f64 * to_ms
                        })
                        .collect();
                    let count = times.len();
                    write!(csv, "{},{w},{h},{label},{name},{count},{active},", gpu.name)?;
                    if count == 0 {
                        writeln!(csv, ",,,{model:?}")?;
                        continue;
                    }
                    let (median, p95) = percentiles(&mut times);
                    writeln!(
                        csv,
                        "{median:.6},{p95:.6},{:.6},{model:?}",
                        times[count - 1]
                    )?;
                    if phase != Start && in_pass.is_none() && active > 0 {
                        ranked.push((name, median));
                    }
                }
                ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
                write!(
                    report,
                    "{w}x{h} {label} GPU median ms ({}/{FRAMES} valid)",
                    frames.len()
                )?;
                for (name, ms) in ranked {
                    write!(report, "  {name}={ms:.4}")?;
                }
                writeln!(report)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use GpuPhase::*;

    #[test]
    #[ignore = "requires a graphics adapter"]
    fn device_without_queries_clears_previous_samples() -> io::Result<()> {
        use glass_lab::view;
        // Request the same device features as normal interactive rendering.
        let gpu = Gpu::new(&view::instance(), None)?;
        let mut stage = Studio::new(&gpu.device, view::RGBA);
        let dir = std::env::temp_dir().join(format!(
            "glass-lab-no-queries-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir)?;
        let files = ["passes.csv", "gpu.csv", "optics.csv"].map(|name| dir.join(name));
        for path in &files {
            std::fs::write(path, "old header\nold samples\n")?;
        }
        let mut report = Vec::new();
        profile(&gpu, &mut stage, &dir, &mut report)?;
        assert!(String::from_utf8_lossy(&report).contains("timestamps unavailable"));
        for path in files {
            let contents = std::fs::read_to_string(&path)?;
            assert!(contents.starts_with("backend,width,height,"));
            assert_eq!(contents.lines().count(), 1);
            std::fs::remove_file(path)?;
        }
        std::fs::remove_dir(dir)
    }

    #[test]
    fn totals_count_repeated_passes_and_distinguish_cached_work() {
        let marks = [
            (Start, false),
            (Copy, true),
            (Glass, true),
            (Ink, false),
            (Blur, false),
            (Copy, true),
            (Glass, true),
            (Copy, false),
            (Ink, false),
        ];
        let costs = intervals(&marks, &[10, 12, 15, 16, 24, 27, 34, 38, 38]).unwrap();
        assert_eq!(phase_cost(&costs, Start, None), Some(28));
        assert_eq!(phase_cost(&costs, Glass, None), Some(10));
        assert_eq!(phase_cost(&costs, Copy, None), Some(9));
        assert_eq!(phase_cost(&costs, Copy, Some(true)), Some(5));
        assert_eq!(phase_cost(&costs, Copy, Some(false)), Some(4));
        assert_eq!(phase_cost(&costs, Ink, None), Some(1));
        assert_eq!(phase_cost(&costs, Background, None), None);
    }

    #[test]
    fn no_tile_transfer_is_distinct_from_a_zero_duration_draw() {
        let marks = [(Start, false), (Copy, true), (Ink, false)];
        let costs = intervals(&marks, &[10, 10, 12]).unwrap();
        assert_eq!(phase_cost(&costs, Copy, None), Some(0));
        assert_eq!(phase_cost(&costs, Copy, Some(true)), Some(0));
        assert_eq!(phase_cost(&costs, Copy, Some(false)), None);
    }

    #[test]
    fn missing_or_nonmonotonic_marks_never_create_fake_durations() {
        let phases = [(Start, false), (Blur, false), (Composite, false)];
        for ticks in [&[10, 12][..], &[10, 9, 13], &[10, 10, 10]] {
            assert!(intervals(&phases, ticks).is_none());
        }
        let costs = intervals(&phases, &[10, 10, 15]).unwrap();
        assert_eq!(phase_cost(&costs, Blur, None), Some(0));
        assert_eq!(phase_cost(&costs, Composite, None), Some(5));
        assert_eq!(phase_cost(&costs, Copy, None), None);
    }
}

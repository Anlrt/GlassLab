//! An offscreen host loop. The host generates a texture, composites onto
//! another target in the same encoder, then submits once per frame.
use super::gpu::percentiles;
use crate::{live::LiveBackdrop, showcase};
use glass_lab::{
    view::{Backdrop, Capture, Compositor, Gpu, OpticalModel, RGBA},
    wgpu::PollType,
};
use std::io::{self, Write};
use std::path::Path;
use std::time::{Duration, Instant};

const SIM_HZ: u32 = 60;
const BATCHES: u32 = 20;
const FRAMES: u32 = 4;
const SOFT_LIMIT: Duration = Duration::from_secs(1);

fn wait(gpu: &Gpu) -> io::Result<()> {
    gpu.device
        .poll(PollType::Wait {
            submission_index: None,
            timeout: Some(Duration::from_secs(10)),
        })
        .map_err(io::Error::other)?;
    Ok(())
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.
}

// Keep first-use costs out of the steady-state batches. The 4K case goes
// first so it sees the first LiveBackdrop of this process. Driver caches
// are intentionally left alone at both resolutions.
fn profile_entry(gpu: &Gpu, out: &Path, report: &mut impl Write) -> io::Result<()> {
    let mut csv = std::fs::File::create(out.join("entry.csv"))?;
    writeln!(
        csv,
        "backend,width,height,case,setup_ms,texture_ms,encode_ms,submit_ms,wait_ms,total_ms"
    )?;
    writeln!(
        report,
        "entry.csv measures one isolated live backdrop draw per case, 4K first. No glass or presentation.\n\
         cold creates a new pipeline with existing driver caches. prewarmed excludes the startup draw below.\n\
         warm reuses the full-size texture. reentry retains the pipeline and recreates the texture.\n\
         CPU wall times include a final GPU wait. Deferred work can fall under submit or wait."
    )?;
    let device = &gpu.device;
    let queue = &gpu.queue;
    wait(gpu)?;
    for size @ (width, height) in [(3840, 2160), (1920, 1080)] {
        let mut live = None;
        for (case, seconds) in [
            ("cold", 0.),
            ("prewarmed", 0.),
            ("warm", 1. / SIM_HZ as f32),
            ("reentry", 1. / SIM_HZ as f32),
        ] {
            if case == "prewarmed" {
                drop(live.take());
                let start = Instant::now();
                live = Some(LiveBackdrop::warmed(device, queue));
                wait(gpu)?;
                writeln!(
                    report,
                    "{width}x{height} live startup including 4x4 draw and wait: {:.3} ms",
                    ms(start.elapsed())
                )?;
            }
            let start = Instant::now();
            let backdrop = live.get_or_insert_with(|| LiveBackdrop::new(device));
            let ready = Instant::now();
            backdrop.prepare_frame(device, size);
            let allocated = Instant::now();
            let mut encoder = device.create_command_encoder(&Default::default());
            let (_, changed) = backdrop.encode_frame(device, queue, &mut encoder, size, seconds);
            if !changed {
                return Err(io::Error::other("Entry benchmark reused cached pixels"));
            }
            let commands = encoder.finish();
            let encoded = Instant::now();
            queue.submit([commands]);
            let submitted = Instant::now();
            wait(gpu)?;
            let done = Instant::now();
            writeln!(
                csv,
                "{},{width},{height},{case},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6}",
                gpu.name,
                ms(ready - start),
                ms(allocated - ready),
                ms(encoded - allocated),
                ms(submitted - encoded),
                ms(done - submitted),
                ms(done - start)
            )?;
            if case == "warm" {
                backdrop.release_frame();
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Case {
    Foreground,
    Glass,
    Live,
}

impl Case {
    fn label(self) -> &'static str {
        match self {
            Self::Foreground => "foreground",
            Self::Glass => "glass-motion",
            Self::Live => "live",
        }
    }

    fn moving_glass(self) -> bool {
        !matches!(self, Self::Foreground)
    }

    fn dynamic(self) -> bool {
        matches!(self, Self::Live)
    }
}

pub(super) fn run(
    gpu: &Gpu,
    out: &Path,
    model: OpticalModel,
    report: &mut impl Write,
) -> io::Result<()> {
    profile_entry(gpu, out, report)?;
    let mut csv = std::fs::File::create(out.join("composition.csv"))?;
    writeln!(
        csv,
        "backend,width,height,case,optics,source,moving_glass,sim_hz,warmup_frames,batches,frames_per_batch,limited,mean_ms,median_batch_ms_per_frame,p95_batch_ms_per_frame"
    )?;
    writeln!(
        report,
        "Composition API. Offscreen CPU + GPU wall time including scene construction, encoding, submission and one wait per batch.\n\
         Host backdrop and glass share one encoder and one submission per frame. No presentation, VSync or readback.\n\
         foreground animates the foreground over stationary glass. glass-motion moves the glass over the same cached source.\n\
         live repeats glass-motion with a freshly rendered wallpaper each frame. All cases advance at a simulated {SIM_HZ} Hz.\n\
         Exclude {FRAMES} warmup frames. Up to {BATCHES} batches of {FRAMES} frames. Stop after a completed batch at {} ms per case.\n\
         Median and nearest-rank p95 refer to batch averages in ms/frame. Compare equal batch counts. See limited in composition.csv.",
        SOFT_LIMIT.as_millis()
    )?;
    let device = &gpu.device;
    let queue = &gpu.queue;
    let mut compositor = Compositor::new(device, RGBA)?;
    compositor.set_optical_model(model);
    let mut wallpaper = LiveBackdrop::new(device);
    for size @ (width, height) in [(1920, 1080), (3840, 2160)] {
        let target = Capture::new(gpu, size);
        for case in [Case::Foreground, Case::Glass, Case::Live] {
            let mut timings = Vec::with_capacity(BATCHES as usize);
            let mut elapsed = Duration::ZERO;
            for batch in 0..=BATCHES {
                let start = Instant::now();
                for i in 0..FRAMES {
                    let seconds = (batch * FRAMES + i) as f32 / SIM_HZ as f32;
                    let scene = showcase::sample(size, seconds, case.moving_glass());
                    let mut encoder = device.create_command_encoder(&Default::default());
                    let source = wallpaper.encode(
                        device,
                        queue,
                        &mut encoder,
                        size,
                        if case.dynamic() { seconds } else { 0. },
                    );
                    let backdrop = if case.dynamic() {
                        Backdrop::dynamic(source)
                    } else {
                        Backdrop::versioned(source, 0)
                    };
                    compositor
                        .encode(
                            queue,
                            &mut encoder,
                            backdrop,
                            target.target(),
                            scene.drawing(),
                        )
                        .map_err(io::Error::other)?;
                    queue.submit([encoder.finish()]);
                }
                wait(gpu)?;
                if batch != 0 {
                    let duration = start.elapsed();
                    timings.push(ms(duration) / f64::from(FRAMES));
                    elapsed += duration;
                    if elapsed >= SOFT_LIMIT {
                        break;
                    }
                }
            }

            let batches = timings.len();
            let limited = batches < BATCHES as usize;
            let mean = timings.iter().sum::<f64>() / batches as f64;
            let (median, p95) = percentiles(&mut timings);
            let name = case.label();
            let source = if case.dynamic() {
                "dynamic"
            } else {
                "versioned"
            };
            writeln!(
                csv,
                "{},{width},{height},{name},{model:?},{source},{},{SIM_HZ},{FRAMES},{batches},{FRAMES},{limited},{mean:.6},{median:.6},{p95:.6}",
                gpu.name,
                case.moving_glass()
            )?;
            writeln!(
                report,
                "{width}x{height} composition {name} batches={batches} limited={limited} ms/frame mean={mean:.3} median={median:.3} p95={p95:.3}"
            )?;
        }
        // Release old intermediate images before allocating the next target.
        compositor.release_targets();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn p95_of_complete_and_limited_batches() {
        let mut complete: Vec<_> = (1..=BATCHES).rev().map(f64::from).collect();
        assert_eq!(percentiles(&mut complete), (10.5, 19.));
        assert_eq!(percentiles(&mut [3., 1., 2.]), (2., 3.));
        assert_eq!(percentiles(&mut [1.]), (1., 1.));
    }
}

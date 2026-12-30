mod comparison;
mod composition;
mod gpu;
mod review;
mod stress;

use super::model::{Hit, Lab};
use glass_lab::optics::{Appearance, Vec2};
use glass_lab::view::{self, Capture, Gpu, OpticalModel, Studio};
use std::io::{self, Write};
use std::path::Path;
use std::time::Instant;

// Scene, variant, and simulated ticks before warmup. Keep all 216 ticks
// of a benchmark inside the collapsed (0–3 s) or expanded (3–7 s) phase.
// Keep the historical workload comparable. The new host-owned workload
// has a separate report under --stress.
const BENCHMARKS: [(usize, &str, u32); 6] = [
    (0, "lens", 0),
    (1, "merge", 0),
    (2, "menu", 0),
    (3, "switch", 0),
    (4, "quick-settings", 90),
    (4, "mixer", 540),
];
const BATCHES: u32 = 8;
const FRAMES: u32 = 24;

fn prepare_scene(app: &mut Lab, scene: usize, ticks: u32) {
    app.activate(Hit::Tab(scene));
    // The last two cases share a tab, so restart its demo clock.
    app.timer = 0.;
    for _ in 0..ticks {
        app.update(1. / 120.);
    }
}

/// Two fixed poses with the same graphics options as the Home appearance run.
pub fn settings(
    out: &Path,
    appearance: Appearance,
    scale: view::BackdropScale,
    half: bool,
) -> io::Result<()> {
    std::fs::create_dir_all(out)?;
    let instance = view::instance();
    let gpu = if half {
        Gpu::with_half_color(&instance, None)?
    } else {
        Gpu::new(&instance, None)?
    };
    let info = gpu.adapter.get_info();
    if info.device_type == glass_lab::wgpu::DeviceType::Cpu {
        return Err(io::Error::other("No hardware adapter for settings preview"));
    }
    let mut stage = Studio::new(&gpu.device, view::RGBA);
    stage.set_backdrop_scale(scale);
    let size = (1920, 1080);
    let image = Capture::new(&gpu, size);
    let mut lab = Lab::new(size);
    lab.appearance = appearance;
    for (target, name) in [
        (Hit::Tab(4), "QuickSettings.png"),
        (Hit::Mixer, "Mixer.png"),
    ] {
        lab.activate(target);
        for _ in 0..120 {
            lab.update(1. / 60.);
        }
        stage.draw(&gpu, image.target(), &lab.draw(&gpu.name));
        image.save(&gpu, out.join(name))?;
    }
    let active = gpu
        .device
        .features()
        .contains(glass_lab::wgpu::Features::SHADER_F16);
    let mut log = std::fs::File::create(out.join("settings.csv"))?;
    writeln!(
        log,
        "backend,adapter,version,backdrop_scale,half_active,increase_contrast,reduce_transparency"
    )?;
    writeln!(
        log,
        "{},\"{}\",{},{:?},{active},{},{}",
        gpu.name,
        info.name.replace('"', "\"\""),
        env!("CARGO_PKG_VERSION"),
        stage.backdrop_scale(),
        appearance.increase_contrast,
        appearance.reduce_transparency
    )
}

pub fn run(mode: &str, out: &Path, model: OpticalModel, appearance: Appearance) -> io::Result<()> {
    std::fs::create_dir_all(out)?;
    let mut report = std::fs::File::create(out.join("results.txt"))?;
    let gpu = if mode == "--stress" {
        Gpu::for_profiling(&view::instance())
    } else {
        Gpu::new(&view::instance(), None)
    }
    .inspect_err(|err| {
        let _ = writeln!(report, "GPU initialization failed: {err}");
    })?;
    let info = gpu.adapter.get_info();
    writeln!(
        report,
        "{}   {:?}   {}",
        gpu.name, info.device_type, info.name
    )?;
    if matches!(mode, "--bench" | "--stress") {
        writeln!(report, "Glass Lab {}", env!("CARGO_PKG_VERSION"))?;
        writeln!(report, "Driver {} {}", info.driver, info.driver_info)?;
        if info.device_type == glass_lab::wgpu::DeviceType::Cpu {
            writeln!(
                report,
                "Skipped the hardware benchmark on a software adapter."
            )?;
            return Err(io::Error::other("No hardware adapter available"));
        }
    }
    writeln!(report, "Optical model {model:?}")?;
    if mode == "--preview" {
        writeln!(report, "{appearance:?}")?;
    }
    let mut stage = Studio::new(&gpu.device, view::RGBA);
    stage.set_optical_model(model);
    if mode == "--ui-review" {
        review::run(&gpu, &mut stage, out)?;
        return writeln!(report, "Completed --ui-review");
    }
    if mode == "--stress" {
        stress::run(&gpu, &mut stage, out, &mut report)?;
        gpu::profile(&gpu, &mut stage, out, &mut report)?;
        drop(stage);
        composition::run(&gpu, out, model, &mut report)?;
        return writeln!(report, "Completed --stress");
    }
    if mode == "--bench" {
        let mut csv = std::fs::File::create(out.join("bench.csv"))?;
        writeln!(
            csv,
            "backend,width,height,scene,layered,mean_ms,slowest_batch_ms,variant,optics"
        )?;
        for size in [(1280, 720), (1920, 1080), (3840, 2160)] {
            let image = Capture::new(&gpu, size);
            for layered in [true, false] {
                let mut app = Lab::new(size);
                app.layered = layered;
                app.optical_model = model;
                writeln!(report, "Glass Lab   layered={layered}")?;
                app.activate(Hit::Auto);
                for (scene, variant, ticks) in BENCHMARKS {
                    prepare_scene(&mut app, scene, ticks);
                    let mut times = vec![];
                    for i in 0..=BATCHES {
                        let start = Instant::now();
                        for _ in 0..FRAMES {
                            app.update(1. / 120.);
                            stage.draw(&gpu, image.target(), &app.draw(&gpu.name));
                        }
                        gpu.device
                            .poll(glass_lab::wgpu::PollType::Wait {
                                submission_index: None,
                                timeout: Some(std::time::Duration::from_secs(10)),
                            })
                            .map_err(io::Error::other)?;
                        if i != 0 {
                            times.push(start.elapsed().as_secs_f64() * 1000. / f64::from(FRAMES));
                        }
                    }
                    let slow = times.iter().copied().fold(0., f64::max);
                    let mean = times.iter().sum::<f64>() / times.len() as f64;
                    writeln!(
                        csv,
                        "{},{},{},{},{layered},{mean:.6},{slow:.6},{variant},{model:?}",
                        gpu.name,
                        size.0,
                        size.1,
                        scene + 1
                    )?;
                    writeln!(
                        report,
                        "{}x{} scene={} variant={variant} ms/frame mean={:.3} slowest batch={:.3}",
                        size.0,
                        size.1,
                        scene + 1,
                        mean,
                        slow
                    )?;
                }
            }
        }
        return Ok(());
    }
    let size = if mode == "--sequence" {
        (1440, 810)
    } else {
        (1600, 900)
    };
    let image = Capture::new(&gpu, size);
    let mut app = Lab::new(size);
    app.optical_model = model;
    app.appearance = appearance;
    // Export historical compositions for regression checks. Benchmark and
    // display modes above use the complete five-tab interface.
    app.reference_layout = true;
    if mode == "--sequence" {
        for n in 0..690 {
            match n {
                18 => app.activate(Hit::Auto),
                86 => {
                    app.auto = false;
                    app.aim(app.layout.center + Vec2::new(-144., -175.));
                }
                114 => app.aim(app.layout.center + Vec2::new(162., 130.)),
                143 => {
                    app.activate(Hit::Tab(1));
                    app.activate(Hit::Auto);
                }
                243 => app.activate(Hit::Mode(true)),
                269 => app.activate(Hit::Wallpaper),
                302 => {
                    app.activate(Hit::Mode(false));
                    app.auto = false;
                    app.activate(Hit::Tab(2));
                }
                326 => app.move_menu(app.layout.center + Vec2::new(147., 98.)),
                346 => app.move_menu(app.layout.center),
                362 | 401 | 445 => app.activate(Hit::Menu),
                380 => app.activate(Hit::Wallpaper),
                465 => {
                    app.activate(Hit::Tab(3));
                    app.activate(Hit::Wallpaper);
                }
                511 | 562 => app.activate(Hit::Switch),
                615 => {
                    app.activate(Hit::Tab(0));
                    app.activate(Hit::Wallpaper);
                    app.activate(Hit::Auto);
                }
                _ => {}
            }
            app.update(1. / 60.);
            stage.draw(&gpu, image.target(), &app.draw(&gpu.name));
            image.save(&gpu, out.join(format!("frame{n:04}.png")))?;
        }
    } else {
        for (i, key) in [
            "Lens",
            "Merge",
            "Menu",
            "Matte",
            "Grid",
            "Help",
            "Switch",
            "QuickSettings",
            "Mixer",
        ]
        .iter()
        .enumerate()
        {
            match i {
                1 => app.activate(Hit::Tab(1)),
                2 => {
                    app.activate(Hit::Tab(2));
                    app.backdrop = 1;
                }
                3 => {
                    app.activate(Hit::Tab(0));
                    app.activate(Hit::Mode(true));
                }
                4 => {
                    app.activate(Hit::Reset);
                    app.backdrop = 2;
                }
                5 => app.activate(Hit::Help),
                6 => {
                    app.activate(Hit::Help);
                    app.activate(Hit::Tab(3));
                    app.backdrop = 0;
                }
                7 => app.activate(Hit::Tab(4)),
                8 => app.activate(Hit::Mixer),
                _ => {}
            }
            for _ in 0..120 {
                app.update(1. / 60.);
            }
            stage.draw(&gpu, image.target(), &app.draw(&gpu.name));
            image.save(&gpu, out.join(format!("{key}.png")))?;
        }
        app.reference_layout = false;
        stage.draw(&gpu, image.target(), &app.draw(&gpu.name));
        image.save(&gpu, out.join("Controls.png"))?;
        comparison::render(&gpu, &mut stage, &out.join("Optics.png"))?;
        let mut demo = Lab::new(size);
        demo.extended_nav = true;
        demo.optical_model = model;
        demo.appearance = appearance;
        demo.activate(Hit::Tab(crate::showcase::INDEX));
        let mut wallpaper = crate::live::LiveBackdrop::new(&gpu.device);
        for (i, name) in ["Composition", "Sunset", "Tide"].iter().enumerate() {
            demo.activate(Hit::Palette(i as u32));
            for _ in 0..180 {
                demo.update(1. / 120.);
            }
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            wallpaper.set_palette(i as u32);
            let source = wallpaper.encode(
                &gpu.device,
                &gpu.queue,
                &mut encoder,
                size,
                demo.show.seconds as f32,
            );
            stage.encode_over(
                &gpu,
                &mut encoder,
                image.target(),
                &demo.draw(&gpu.name),
                source,
                true,
            );
            gpu.queue.submit([encoder.finish()]);
            image.save(&gpu, out.join(format!("{name}.png")))?;
        }
        app.profile.specular = 0.86;
        std::fs::write(out.join("material.json"), app.profile.to_json()?)?;
    }
    writeln!(report, "Completed {mode}")
}

#[test]
fn quick_benchmarks_keep_the_mixer_in_the_requested_state() {
    let mut app = Lab::new((1920, 1080));
    app.activate(Hit::Auto);
    for (scene, label, ticks) in BENCHMARKS {
        if scene != 4 {
            continue;
        }
        prepare_scene(&mut app, scene, ticks);
        for _ in 0..=BATCHES {
            for _ in 0..FRAMES {
                app.update(1. / 120.);
            }
            app.draw("DX12");
            let expanded = app.targets.iter().any(|&(_, hit)| hit == Hit::Level(2));
            assert_eq!(expanded, label == "mixer", "{label} at {} s", app.timer);
        }
    }
}

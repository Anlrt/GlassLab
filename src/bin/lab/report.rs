mod gpu;
mod stress;

use super::model::{Hit, Lab, SCENES};
use glass_lab::optics::Vec2;
use glass_lab::view::{self, Capture, Gpu, Studio};
use std::io::{self, Write};
use std::path::Path;
use std::time::Instant;

pub fn run(mode: &str, out: &Path) -> io::Result<()> {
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
    let mut stage = Studio::new(&gpu.device, view::RGBA);
    if mode == "--stress" {
        stress::run(&gpu, &mut stage, out, &mut report)?;
        gpu::profile(&gpu, &mut stage, out, &mut report)?;
        return writeln!(report, "Completed --stress");
    }
    if mode == "--bench" {
        let mut csv = std::fs::File::create(out.join("bench.csv"))?;
        writeln!(
            csv,
            "backend,width,height,scene,layered,mean_ms,slowest_batch_ms"
        )?;
        for size in [(1280, 720), (1920, 1080), (3840, 2160)] {
            let image = Capture::new(&gpu, size);
            for layered in [true, false] {
                let mut app = Lab::new(size);
                app.layered = layered;
                writeln!(report, "Glass Lab   layered={layered}")?;
                app.activate(Hit::Auto);
                for scene in 0..SCENES {
                    app.activate(Hit::Tab(scene));
                    let mut times = vec![];
                    for i in 0..=8 {
                        let start = Instant::now();
                        for _ in 0..24 {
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
                            times.push(start.elapsed().as_secs_f64() * 1000. / 24.);
                        }
                    }
                    let slow = times.iter().copied().fold(0., f64::max);
                    let mean = times.iter().sum::<f64>() / times.len() as f64;
                    writeln!(
                        csv,
                        "{},{},{},{},{layered},{mean:.6},{slow:.6}",
                        gpu.name,
                        size.0,
                        size.1,
                        scene + 1
                    )?;
                    writeln!(
                        report,
                        "{}x{} scene={} ms/frame mean={:.3} slowest batch={:.3}",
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
        for (i, key) in ["Lens", "Merge", "Menu", "Matte", "Grid", "Help", "Switch"]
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
                _ => {}
            }
            for _ in 0..120 {
                app.update(1. / 60.);
            }
            stage.draw(&gpu, image.target(), &app.draw(&gpu.name));
            image.save(&gpu, out.join(format!("{key}.png")))?;
        }
        app.profile.specular = 0.86;
        std::fs::write(out.join("material.json"), app.profile.to_json()?)?;
    }
    writeln!(report, "Completed {mode}")
}

//! Fixed viewport, local data and simulated 60 Hz. Timings exclude setup,
//! screenshots and presentation. A GPU wait ends each four-frame batch.
use super::{Home, Input};
use glass_lab::{
    collection::Collection,
    view::{self, Capture, Gpu, Size, Studio},
    wgpu::PollType,
};
use std::{
    fs::{self, File},
    hint::black_box,
    io::{self, Write},
    path::Path,
    time::{Duration, Instant},
};

const SIZE: Size = (1440, 810);
const DT: f32 = 1. / 60.;
const WARMUP: usize = 4;
const BATCHES: usize = 16;
const FRAMES: usize = 4;

// Isolate the linear, data-dependent part of initialization from navigation.
// Each index starts empty. Destruction is outside the measurement.
fn index_us(count: usize) -> f64 {
    let mut total = Duration::ZERO;
    for _ in 0..8 {
        let mut list = Collection::default();
        let start = Instant::now();
        list.set_items(0..count);
        black_box(&list);
        total += start.elapsed();
    }
    total.as_secs_f64() * 1e6 / 8.
}

#[derive(Clone, Copy)]
enum Scene {
    Home,
    Library,
    Dialog,
    Audio,
}

impl Scene {
    fn name(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Library => "library",
            Self::Dialog => "dialog",
            Self::Audio => "audio",
        }
    }

    fn prepare(self, home: &mut Home, size: Size) {
        home.resize(size);
        if matches!(self, Self::Library | Self::Dialog) {
            home.input(Input::Library);
        }
        settle(home);
        match self {
            Self::Dialog => home.input(Input::Confirm),
            Self::Audio => home.input(Input::Audio),
            _ => return,
        };
        settle(home);
    }

    fn navigation(self, batch: usize, count: usize) -> Input {
        use Input::*;
        // Warm up in place, then travel eight items/rows in each direction.
        let forward = if batch < WARMUP {
            batch.is_multiple_of(2)
        } else {
            batch - WARMUP < BATCHES / 2
        };
        match self {
            Self::Home => {
                if forward {
                    Right
                } else {
                    Left
                }
            }
            // Ten items fit entirely, so visit them in linear order.
            Self::Library if count == 10 => {
                if forward {
                    Next
                } else {
                    Prev
                }
            }
            Self::Library => {
                if forward {
                    Down
                } else {
                    Up
                }
            }
            Self::Dialog => [Right, Left][batch % 2],
            Self::Audio => [Right, Down, Left, Up, Left, Down, Right, Up][batch % 8],
        }
    }
}

fn settle(home: &mut Home) {
    for _ in 0..180 {
        if !home.step(DT) {
            break;
        }
    }
}

pub(super) fn field(text: &str) -> String {
    format!(
        "\"{}\"",
        text.trim().replace('"', "\"\"").replace(['\r', '\n'], " ")
    )
}

struct Renderer {
    gpu: Gpu,
    studio: Studio,
    target: Capture,
}

impl Renderer {
    fn wait(&self) -> io::Result<()> {
        self.gpu
            .device
            .poll(PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(10)),
            })
            .map_err(io::Error::other)?;
        Ok(())
    }

    fn redraw(&mut self, home: &mut Home) {
        self.studio
            .draw(&self.gpu, self.target.target(), home.draw());
    }

    // Measure the first completed offscreen frame separately. An idle redraw
    // is a forced, unchanged frame. A sleeping window submits no such work.
    fn phases(&mut self, home: &mut Home, startup: Option<Duration>) -> io::Result<String> {
        let start = Instant::now();
        self.redraw(home);
        self.wait()?;
        let first = start.elapsed().as_secs_f64() * 1000.;
        let mut idle = Duration::ZERO;
        const IDLE_BATCHES: usize = 4;
        for _ in 0..IDLE_BATCHES {
            let start = Instant::now();
            for _ in 0..FRAMES {
                self.redraw(home);
            }
            self.wait()?;
            idle += start.elapsed();
        }
        let ms = idle.as_secs_f64() * 1000. / (IDLE_BATCHES * FRAMES) as f64;
        let init = startup
            .map(|s| format!("{:.4}", s.as_secs_f64() * 1000.))
            .unwrap_or_default();
        Ok(format!(
            ",{:?},{:?},{init},{first:.5},{ms:.5}",
            self.studio.optical_model(),
            home.graphics.scale
        ))
    }

    fn save(&mut self, home: &mut Home, out: &Path, name: &str) -> io::Result<()> {
        self.studio
            .draw(&self.gpu, self.target.target(), home.draw());
        self.target.save(&self.gpu, out.join(format!("{name}.png")))
    }

    // Capture held lenses separately, after timing, so the benchmark still
    // starts from exactly the same state on every run.
    fn held_lenses(&mut self, home: &mut Home, out: &Path) -> io::Result<()> {
        use super::{Action, Vec2};
        let nav = home.header.bounds(Action::Pages).unwrap();
        let p = nav.center() - Vec2::X * (nav.width * 0.25);
        home.input(Input::PointerDown(p));
        home.input(Input::PointerMove(nav.center()));
        for _ in 0..10 {
            home.step(DT);
        }
        self.save(home, out, "navigation-drag")?;
        home.input(Input::Cancel);
        home.input(Input::Audio);
        settle(home);
        let panel = home.overlay_target();
        let channel = home.popup.bounds(Action::Channel(0)).unwrap();
        let thumb = home
            .popup
            .get::<super::GlassSlider>(Action::Channel(0))
            .unwrap()
            .thumb(channel);
        let start = thumb.rect.center() + Vec2::new(panel.x, panel.y);
        home.input(Input::PointerDown(start));
        home.input(Input::PointerMove(start - Vec2::X * 64.));
        for _ in 0..10 {
            home.step(DT);
        }
        self.save(home, out, "audio-drag")
    }

    fn measure(
        &mut self,
        home: &mut Home,
        scene: Scene,
        csv: &mut File,
        extra: &str,
    ) -> io::Result<()> {
        let items = home.active().list.len();
        let indexing = index_us(items);
        let mut visible = 0;
        let mut drawn = 0;
        let mut retained = 0;
        let mut passes = 0;
        let mut update = Duration::ZERO;
        let mut paint = Duration::ZERO;
        let mut wall = Duration::ZERO;
        for batch in 0..WARMUP + BATCHES {
            let start = Instant::now();
            for frame in 0..FRAMES {
                let t = Instant::now();
                if frame == 0 {
                    home.input(scene.navigation(batch, items));
                }
                home.step(DT);
                let layout_done = Instant::now();
                let drawing = home.draw();
                let painted = Instant::now();
                self.studio.draw(&self.gpu, self.target.target(), drawing);
                if batch >= WARMUP {
                    update += layout_done - t;
                    paint += painted - layout_done;
                    let shelf = home.active();
                    visible = visible.max(shelf.list.visible().len());
                    retained = retained.max(shelf.cells.len());
                    drawn = drawn.max(home.drawn);
                    passes = passes.max(home.canvas.pass_count());
                }
            }
            self.wait()?;
            if batch >= WARMUP {
                wall += start.elapsed();
            }
        }
        let frames = BATCHES * FRAMES;
        let us = |d: Duration| d.as_secs_f64() * 1e6 / frames as f64;
        let info = self.gpu.adapter.get_info();
        writeln!(
            csv,
            "{},{},{},{},{items},{},{frames},{visible},{drawn},{retained},{passes},{indexing:.3},{:.3},{:.3},{:.3},{:.5},{},{},{},{:?},{},{},{},{}{extra}",
            self.gpu.name,
            home.size.0,
            home.size.1,
            scene.name(),
            home.reduced,
            us(update),
            us(paint),
            us(update + paint),
            us(wall) / 1000.,
            field(&info.name),
            field(&format!("{} {}", info.driver, info.driver_info)),
            env!("CARGO_PKG_VERSION"),
            self.studio.backdrop_scale(),
            home.graphics.half_color,
            self.gpu
                .device
                .features()
                .contains(glass_lab::wgpu::Features::SHADER_F16),
            home.graphics.appearance.increase_contrast,
            home.graphics.appearance.reduce_transparency
        )
    }
}

const HEADER: &str = "backend,width,height,scene,items,reduced_motion,frames,visible_max,drawn_max,retained_max,passes_max,index_us,update_us,paint_us,host_us,wall_ms,adapter,driver,version,backdrop_scale,half_requested,half_active,increase_contrast,reduce_transparency";

/// One process per requested appearance. Keep the 1440 × 810 baseline
/// report and the paired animation input sequence independent of this mode.
pub(super) fn appearance(home: &mut Home, out: &Path, launch: Instant) -> io::Result<()> {
    fs::create_dir_all(out)?;
    let graphics = home.graphics;
    let reduced = home.reduced;
    let gpu = graphics.gpu(&view::instance(), None)?;
    if gpu.adapter.get_info().device_type == glass_lab::wgpu::DeviceType::Cpu {
        return Err(io::Error::other(
            "No hardware adapter for appearance comparison",
        ));
    }
    let hd = (1920, 1080);
    let mut renderer = Renderer {
        studio: graphics.studio(&gpu, view::RGBA),
        target: Capture::new(&gpu, hd),
        gpu,
    };
    let mut csv = File::create(out.join("appearance.csv"))?;
    writeln!(
        csv,
        "{HEADER},optics,scale_requested,init_ms,first_draw_ms,idle_redraw_ms"
    )?;
    let mut initial = true;
    for size in [hd, (3840, 2160)] {
        if size != hd {
            renderer.studio.release_targets();
            renderer.target = Capture::new(&renderer.gpu, size);
        }
        for scene in [Scene::Home, Scene::Audio] {
            if !initial {
                *home = Home::new(1_000);
                home.graphics = graphics;
                if reduced {
                    home.input(Input::Reduce);
                }
            }
            scene.prepare(home, size);
            let extra = renderer.phases(home, initial.then(|| launch.elapsed()))?;
            initial = false;
            if size == hd {
                renderer.save(home, out, scene.name())?;
            }
            renderer.measure(home, scene, &mut csv, &extra)?;
        }
        if size == hd {
            let mut held = Home::new(1_000);
            held.graphics = graphics;
            if reduced {
                held.input(Input::Reduce);
            }
            Scene::Home.prepare(&mut held, hd);
            renderer.held_lenses(&mut held, out)?;
        }
    }
    Ok(())
}

pub(super) fn run(home: &mut Home, out: &Path) -> io::Result<()> {
    fs::create_dir_all(out)?;
    let graphics = home.graphics;
    let gpu = graphics.gpu(&view::instance(), None)?;
    let mut renderer = Renderer {
        studio: graphics.studio(&gpu, view::RGBA),
        target: Capture::new(&gpu, SIZE),
        gpu,
    };
    let mut csv = File::create(out.join("home.csv"))?;
    writeln!(csv, "{HEADER}")?;
    let reduced = home.reduced;
    for (scene, count) in [
        (Scene::Home, 1000),
        (Scene::Library, 10),
        (Scene::Library, 100),
        (Scene::Library, 1000),
        (Scene::Dialog, 1000),
        (Scene::Audio, 1000),
    ] {
        if !matches!(scene, Scene::Home) {
            *home = Home::new(count);
            home.graphics = graphics;
            if reduced {
                home.input(Input::Reduce);
            }
        }
        scene.prepare(home, SIZE);
        if count == 1000 {
            renderer.save(home, out, scene.name())?;
        }
        renderer.measure(home, scene, &mut csv, "")?;
    }
    let mut held = Home::new(1_000);
    held.graphics = graphics;
    if reduced {
        held.input(Input::Reduce);
    }
    held.resize(SIZE);
    settle(&mut held);
    renderer.held_lenses(&mut held, out)
}

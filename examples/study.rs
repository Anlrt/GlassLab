//! Light-field material study. Run with cargo run --release --features study-optics --example study
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use glass_lab::{
    fluid::Droplet,
    optics::{Animated, Glass, Material, Rect, Refraction, Shape, Spring, Vec2},
    view::{self, Canvas, Capture, Composition, Drawing, Gpu, Ink, Size, Studio},
};
use std::io;

#[cfg(feature = "study-optics")]
#[path = "study/benchmark.rs"]
mod benchmark;

#[path = "study/motion.rs"]
mod motion;
#[path = "study/scene.rs"]
mod scene;
#[path = "study/window.rs"]
mod window;

const SIZE: Size = (1902, 732);
const TOGGLE: usize = 0;
const BLUE: usize = 1;
const HUE: usize = 2;
const BEAD: usize = 3;
const PLUS: usize = 4;
const TOGGLE_RAIL: Rect = Rect::new(509., 123.25, 281.5, 125.5);
const ORIGIN: [Vec2; 5] = [
    Vec2::new(680., 184.5),
    Vec2::new(468., 486.),
    Vec2::new(1592., 249.),
    Vec2::new(1347., 138.),
    Vec2::new(896.5, 388.5),
];
const EXTENT: [Vec2; 5] = [
    Vec2::new(268., 174.),
    Vec2::new(257., 166.),
    Vec2::splat(168.),
    Vec2::splat(168.),
    Vec2::splat(174.),
];
struct Study {
    canvas: Composition,
    size: Size,
    guides: bool,
    model: view::OpticalModel,
    state: motion::State,
}

impl Default for Study {
    fn default() -> Self {
        Self {
            canvas: Composition::new(SIZE, 1.),
            size: SIZE,
            guides: true,
            model: view::OpticalModel::Projected,
            state: motion::State::default(),
        }
    }
}

impl Study {
    fn title(&self) -> &'static str {
        match self.model {
            view::OpticalModel::Projected => "Glass Lab · Projected",
            #[cfg(feature = "study-optics")]
            view::OpticalModel::Study => "Glass Lab · Optical Study 0.6.4",
            _ => "Glass Lab · Enhanced 0.6.3",
        }
    }

    fn model(&self) -> view::OpticalModel {
        self.model
    }

    fn transform(&self) -> (f32, Vec2) {
        let size = Vec2::new(self.size.0 as f32, self.size.1 as f32);
        let reference = Vec2::new(SIZE.0 as f32, SIZE.1 as f32);
        let scale = (size / reference).min_element().max(0.001);
        (scale, (size / scale - reference) * 0.5)
    }

    fn frame(&mut self, size: Size) -> &Drawing {
        self.size = size;
        let (scale, origin) = self.transform();
        self.canvas.reset(size, scale);
        self.canvas.set_light_angle(-88.6);
        self.canvas.set_reflection_shift(Vec2::new(0.72, 0.));
        scene::draw(&mut self.canvas, &self.state, scale, origin, self.guides);
        self.canvas.drawing()
    }
}

fn main() -> io::Result<()> {
    let mut study = Study::default();
    let mut output = None;
    let mut film = false;
    let mut size = SIZE;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        #[cfg(feature = "study-optics")]
        if arg == "--benchmark" {
            let path = args
                .next()
                .ok_or_else(|| io::Error::other("--benchmark needs a CSV filename"))?;
            return benchmark::run(std::path::Path::new(&path));
        }
        #[cfg(feature = "study-optics")]
        if arg == "--reference" {
            study.model = view::OpticalModel::Study;
            continue;
        }
        if arg == "--clean" {
            study.guides = false;
        } else if arg == "--baseline" {
            study.model = view::OpticalModel::Enhanced;
        } else if arg == "--play" {
            study.play();
        } else if arg == "--2x" {
            size = (SIZE.0 * 2, SIZE.1 * 2);
        } else if arg == "--preview" || arg == "--frames" {
            film = arg == "--frames";
            output = Some(std::path::PathBuf::from(
                args.next()
                    .ok_or_else(|| io::Error::other("missing output path"))?,
            ));
        } else {
            return Err(io::Error::other(
                "Use --clean, --baseline, --play, --2x, --preview FILE, --frames DIRECTORY or --benchmark CSV (study-optics)",
            ));
        }
    }
    let Some(path) = output else {
        return window::run(study);
    };
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, view::RGBA);
    studio.set_optical_model(study.model());
    let target = Capture::new(&gpu, size);
    if film {
        std::fs::create_dir_all(&path)?;
        study.state.time = Some(0.);
        for i in 0..motion::FRAMES {
            studio.draw(&gpu, target.target(), study.frame(size));
            target.save(&gpu, path.join(format!("{i:04}.png")))?;
            study.step(1. / 60.);
        }
    } else {
        studio.draw(&gpu, target.target(), study.frame(size));
        target.save(&gpu, path)?;
    }
    Ok(())
}

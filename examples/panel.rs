//! A floating, simulated Control Panel. No system settings or audio are changed.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use glass_lab::{
    controls::{PanelPart, PanelRail, PanelStyle},
    optics::{Animated, Glass, Rect, Spring, Vec2},
    view::{self, Canvas, Capture, Composition, Drawing, Gpu, Ink, Size, Studio},
};
use std::{io, path::PathBuf};
use winit::keyboard::KeyCode;

#[path = "panel/benchmark.rs"]
mod benchmark;
#[path = "panel/icons.rs"]
mod icons;
#[path = "panel/input.rs"]
mod input;
#[path = "panel/scene.rs"]
mod scene;
#[cfg(test)]
#[path = "panel/tests.rs"]
mod tests;
#[path = "panel/window.rs"]
mod window;

use input::Action;

const SIZE: Size = (1600, 900);
const WALLS: &[(u32, &str)] = &[
    (5, "Лагуна"),
    (6, "Перевал"),
    (4, "Сияние"),
    (1, "Шёлк"),
    (0, "Океан"),
    (3, "Свои обои"),
];
const TRACKS: [(&str, &str); 3] = [
    ("Afterglow", "North Coast"),
    ("Night Drive", "Juniper"),
    ("Low Tide", "Paper Skies"),
];

struct Panel {
    frame: Composition,
    size: Size,
    state: State,
    photo: Option<PathBuf>,
    loaded: bool,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            frame: Composition::new(SIZE, 1.),
            size: SIZE,
            state: State::default(),
            photo: None,
            loaded: false,
        }
    }
}

struct State {
    open: Animated,
    caption: Animated,
    caption_time: f32,
    anchor: Option<Vec2>,
    position: Option<[Animated; 2]>,
    hover: Option<Action>,
    focus: Option<Action>,
    held: Option<Action>,
    emphasis: [Animated; Action::ALL.len()],
    rails: [PanelRail; 2],
    wifi: Animated,
    bluetooth: Animated,
    broadcast: Animated,
    quiet: Animated,
    clarity: Animated,
    tint: Animated,
    playing: bool,
    track: usize,
    wall: usize,
    hint: String,
    hint_time: f32,
}

impl Default for State {
    fn default() -> Self {
        let on = Animated::new(1., Spring::SNAPPY);
        let off = Animated::new(0., Spring::SNAPPY);
        Self {
            open: off,
            caption: off,
            caption_time: 0.,
            anchor: None,
            position: None,
            hover: None,
            focus: None,
            held: None,
            emphasis: [off; Action::ALL.len()],
            rails: [PanelRail::new(0.64), PanelRail::new(0.78)],
            wifi: on,
            bluetooth: on,
            broadcast: off,
            quiet: off,
            clarity: off,
            tint: off,
            playing: false,
            track: 0,
            wall: 0,
            hint: String::new(),
            hint_time: 0.,
        }
    }
}

impl Panel {
    fn resize(&mut self, size: Size) {
        if self.size != size {
            self.state.anchor = None;
            self.state.position = None;
        }
        self.size = size;
    }

    fn frame(&mut self, size: Size) -> &Drawing {
        self.resize(size);
        let layout = self.layout();
        self.frame.reset(size, layout.scale);
        self.frame.set_light_angle(-90.);
        self.frame.set_reflection_shift(Vec2::new(0.25, 0.));
        self.frame.set_backdrop(WALLS[self.state.wall].0);
        scene::draw(&mut self.frame, &self.state, layout);
        self.frame.drawing()
    }

    fn prepare(&mut self, studio: &mut Studio) {
        if let Some(path) = self.photo.take() {
            self.drop_wallpaper(path, studio);
        }
    }

    fn drop_wallpaper(&mut self, path: PathBuf, studio: &mut Studio) {
        if path.is_file() && studio.photo(&path).is_ok() {
            self.loaded = true;
            self.state.wall = WALLS.len() - 1;
            self.state.reveal_wall();
        } else {
            self.state.notice("Не удалось открыть PNG или JPEG");
        }
    }
}

// Deterministic walkthrough driven by the same state and springs as the window.
fn walkthrough(panel: &mut Panel, i: u32) {
    use KeyCode::*;
    match i {
        18 | 472 => {
            panel.key(Tab, false);
        }
        68..=117 | 384..=433 => {
            let sound = i >= 384;
            let start = if sound { 384 } else { 68 };
            let t = (i - start) as f32 / 49.;
            let action = if sound {
                Action::Sound
            } else {
                Action::Display
            };
            let x = 0.54 + 0.34 * (t * 5. + 2.7).sin();
            let pos = panel.layout().point(action, x);
            panel.pointer(Some(pos));
            if i == start {
                panel.press(pos);
            }
        }
        118 | 291 | 434 => {
            panel.release();
            panel.pointer(None);
        }
        148 | 335 => {
            panel.key(KeyM, false);
        }
        190 | 312 => {
            panel.key(KeyT, false);
        }
        216..=290 => {
            let u = (i - 216) as f32 / 74.;
            let t = (std::f32::consts::PI * u).sin().powi(2);
            let p = Vec2::new(1220. - 490. * t, 78. + 135. * t);
            if i == 216 {
                panel.press(p);
            } else {
                panel.pointer(Some(p));
            }
        }
        354 => {
            panel.key(KeyW, false);
        }
        _ => {}
    }
}

fn main() -> io::Result<()> {
    let mut panel = Panel::default();
    let mut output = None;
    let mut film = false;
    let mut held = false;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        let mut next = || {
            args.next()
                .ok_or_else(|| io::Error::other("Missing argument"))
        };
        if arg == "--benchmark" {
            return benchmark::run(&PathBuf::from(next()?));
        } else if arg == "--tab-replay" {
            return window::run_replay(panel, PathBuf::from(next()?));
        } else if arg == "--samples" {
            return benchmark::samples(&PathBuf::from(next()?));
        } else if arg == "--preview" || arg == "--frames" {
            film = arg == "--frames";
            output = Some(PathBuf::from(next()?));
        } else if arg == "--wall" {
            let value = next()?;
            panel.state.wall = value
                .to_string_lossy()
                .parse::<usize>()
                .ok()
                .filter(|&v| (1..WALLS.len()).contains(&v))
                .ok_or_else(|| io::Error::other("Use --wall 1..5"))?
                - 1;
        } else if arg == "--photo" {
            panel.photo = Some(PathBuf::from(next()?));
        } else if arg == "--clear" {
            panel.state.clarity.snap(1.);
        } else if arg == "--tint" {
            panel.state.tint.snap(1.);
        } else if arg == "--held" {
            held = true;
        } else {
            return Err(io::Error::other(
                "Use --wall 1..5, --photo PATH, --clear, --tint, --preview PNG [--held], --frames DIRECTORY, --samples DIRECTORY, --tab-replay CSV or --benchmark CSV",
            ));
        }
    }
    let Some(path) = output else {
        panel.state.show(true);
        return window::run(panel);
    };
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, view::RGBA);
    studio.set_optical_model(view::OpticalModel::Projected);
    if let Some(photo) = panel.photo.take() {
        studio.photo(&photo).map_err(io::Error::other)?;
        panel.loaded = true;
        panel.state.wall = WALLS.len() - 1;
    }
    let target = Capture::new(&gpu, SIZE);
    if film {
        std::fs::create_dir_all(&path)?;
        for i in 0..510 {
            walkthrough(&mut panel, i);
            panel.step(1. / 60.);
            studio.draw(&gpu, target.target(), panel.frame(SIZE));
            target.save(&gpu, path.join(format!("{i:04}.png")))?;
        }
    } else {
        panel.state.open.snap(1.);
        if held {
            panel.press(panel.layout().point(Action::Display, 0.64));
            for _ in 0..40 {
                panel.step(1. / 60.);
            }
        }
        studio.draw(&gpu, target.target(), panel.frame(SIZE));
        target.save(&gpu, path)?;
    }
    Ok(())
}

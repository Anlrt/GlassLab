//! A tiny host application using only Glass Lab's public API.
//! cargo run --release --example controls
//! cargo run --release --no-default-features --features drawing --example controls -- --preview controls.png
//! The winit adapter is optional. This file also renders without a window.
#![cfg_attr(
    all(windows, feature = "desktop", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use Control::*;
#[cfg(test)]
use glass_lab::ui::Phase;
use glass_lab::{
    Profile,
    controls::{GlassPanel, GlassSlider, GlassTile, SegmentedControl, Slider},
    layout::{Align, Key},
    optics::{Color, Rect, Vec2},
    ui::Form,
    view::{self, Capture, Composition, Drawing, Gpu, Ink, Size, Studio},
};
use std::io;

#[cfg(any(feature = "desktop", test))]
use glass_lab::{
    controls::{Event, GlassMenu},
    routing::{Direction, Source},
};

#[cfg(feature = "desktop")]
#[path = "controls/window.rs"]
mod window;

const PANEL: Vec2 = Vec2::new(824., 480.);
const ANGLES: [f32; 4] = [-34., 0., 45., 90.];

fn layout(size: Size) -> (f32, Rect) {
    let px = Vec2::new(size.0 as f32, size.1 as f32);
    let scale = (px / (PANEL + Vec2::new(96., 96.))).min_element();
    (scale, Rect::centered(px / scale * 0.5, PANEL))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
enum Control {
    Background,
    Depth,
    Frost,
    Reduce,
    Reset,
    Light,
    Dispersion,
}

impl Control {
    fn key(self) -> Key {
        Key::ROOT.child(self)
    }
}

// Only committed values belong to the application.
struct Preferences {
    background: usize,
    depth: f32,
    frost: f32,
    reduce: bool,
    light: usize,
    dispersion: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            background: 0,
            depth: 47.,
            frost: 13.,
            reduce: false,
            light: 0,
            dispersion: true,
        }
    }
}

struct Settings {
    prefs: Preferences,
    form: Form<'static>,
    scene: Composition,
}

impl Default for Settings {
    fn default() -> Self {
        let mut settings = Self {
            prefs: Preferences::default(),
            form: Form::default(),
            scene: Composition::new((1, 1), 1.),
        };
        settings.sync();
        settings
    }
}

#[cfg(any(feature = "desktop", test))]
impl Settings {
    fn apply_changes(&mut self) {
        if self.form.has_commits() {
            self.sync();
        }
    }

    fn input(&mut self, event: Event) {
        if self.form.input(event) {
            self.sync();
        }
    }

    fn navigate(&mut self, direction: i32, source: Source) {
        // Walk the menu vertically. Leave at either end of the list.
        let menu = self.form.ui.get::<GlassMenu>(Light.key()).unwrap();
        if menu.focused() && (0..ANGLES.len() as i32).contains(&(menu.preview() as i32 + direction))
        {
            self.form.ui.action(Event::Step(direction), source, false);
        } else {
            let way = if direction < 0 {
                Direction::Previous
            } else {
                Direction::Next
            };
            self.form.ui.navigate(way, source);
        }
        self.apply_changes();
    }
}

impl Settings {
    fn sync(&mut self) {
        // A reset or motion change affects fields declared earlier. The
        // second pass reads the final model without replaying the action.
        if self.declare() {
            self.declare();
        }
    }

    fn declare(&mut self) -> bool {
        let p = &mut self.prefs;
        let reduce = p.reduce;
        let mut reset = false;
        self.form
            .build(Rect::new(0., 0., PANEL.x, PANEL.y), reduce, |ui| {
                // Preserve focus order independently of visual position.
                ui.stack(|ui| {
                    ui.column(|ui| {
                        ui.key(Background.key())
                            .segments(&["Aurora", "Sunset", "Grid"], &mut p.background);
                        ui.spacer().height(65.);
                        ui.key(Depth.key())
                            .glass_slider("", &mut p.depth)
                            .range(1.0..=80.)
                            .increment(1.);
                        ui.spacer().height(67.);
                        ui.key(Frost.key())
                            .slider("", &mut p.frost)
                            .range(0.0..=40.)
                            .increment(1.)
                            .accent(0x99ccff)
                            .height(22.);
                        ui.spacer().height(48.);
                        ui.row(|ui| {
                            ui.key(Reduce.key()).toggle("", &mut p.reduce).fit();
                        })
                        .align(Align::End, Align::Center)
                        .insets(0., 0., 4., 0.);
                    })
                    .gap(0.)
                    .insets(40., 96., 312., 0.);
                    ui.row(|ui| {
                        reset = ui
                            .key(Reset.key())
                            .button("Reset")
                            .accent(0xa6fff0)
                            .size(111., 44.)
                            .clicked();
                    })
                    .align(Align::End, Align::Center)
                    .insets(40., 27., 312., 0.);
                    ui.column(|ui| {
                        ui.key(Light.key())
                            .menu(&["−34°", "0°", "+45°", "+90°"], &mut p.light)
                            .fill_height(1.);
                        ui.key(Dispersion.key())
                            .tile("Dispersion", &mut p.dispersion)
                            .status("Off", "On")
                            .size(210., 78.);
                    })
                    .gap(32.)
                    .align(Align::Center, Align::Start)
                    .insets(576., 86., 34., 48.)
                    .fill();
                })
                .fill();
            });
        if reset {
            *p = Preferences {
                reduce: p.reduce,
                ..Preferences::default()
            };
        }
        reset || p.reduce != reduce
    }

    fn draw(&mut self, size: Size) -> &Drawing {
        let (scale, rect) = layout(size);
        let scene = &mut self.scene;
        scene.reset(size, scale);
        scene.set_light_angle(ANGLES[self.prefs.light]);

        // Read previews and animated positions directly from the live controls.
        let depth = self.form.ui.get::<GlassSlider>(Depth.key()).unwrap();
        let frost = self.form.ui.get::<Slider>(Frost.key()).unwrap();
        let dispersion = self.form.ui.get::<GlassTile>(Dispersion.key()).unwrap();
        let background = self
            .form
            .ui
            .get::<SegmentedControl>(Background.key())
            .unwrap();
        scene.set_backdrop(background.preview() as u32);
        let mut material = Profile::matte().material();
        material.depth = 1. + 79. * depth.fraction();
        material.frost = 40. * frost.fraction();
        material.dispersion = 0.62 * dispersion.position().clamp(0., 1.);
        material.dim = 0.31;
        material.tint = Some(Color::hex(0x091830).with_alpha(0.52));
        let panel = GlassPanel::new().radius(46.).material(material);
        self.form.panel(&mut scene.root(), rect, panel, |group| {
            group.content(|c| {
                let white = Ink(0xf4faff, 1.);
                let soft = Ink(0xc0d4ef, 1.);
                c.text("Glass settings", [40., 48.], 30., white, true, 0.);
                c.fill(Rect::new(549., 38., 1., 404.), 0., Ink(0xbedfff, 0.18));
                c.text("Light angle", [597., 49.], 21., white, true, 0.);
                c.text("Depth", [41., 183.], 19., white, true, 0.);
                c.text("Blur", [41., 301.], 19., white, true, 0.);
                c.text(
                    &format!("{:.0} pt", depth.preview()),
                    [511., 183.],
                    18.,
                    Ink(0x99ffed, 1.),
                    true,
                    1.,
                );
                c.text(
                    &format!("{:.0} pt", frost.preview()),
                    [511., 301.],
                    18.,
                    Ink(0x99ccff, 1.),
                    true,
                    1.,
                );
                c.fill(Rect::new(40., 377., 472., 1.), 0., Ink(0xbedfff, 0.18));
                c.text("Reduce motion", [41., 416.], 19., white, true, 0.);
                c.text(
                    if self.prefs.reduce { "On" } else { "Off" },
                    [391., 416.],
                    16.,
                    soft,
                    false,
                    1.,
                );
            });
        });
        debug_assert_eq!(scene.pass_count(), 2);
        scene.drawing()
    }
}

fn main() -> io::Result<()> {
    let mut settings = Settings::default();
    let mut args = std::env::args_os().skip(1);
    let mut path = None;
    while let Some(arg) = args.next() {
        if arg == "--reduced-motion" {
            settings.prefs.reduce = true;
            settings.sync();
        } else if arg == "--preview" {
            path = Some(
                args.next()
                    .ok_or_else(|| io::Error::other("Expected a PNG path"))?,
            );
        } else {
            return Err(io::Error::other("Use --reduced-motion or --preview PATH"));
        }
    }
    if let Some(path) = path {
        settings.form.ui.step(0.);
        let gpu = Gpu::new(&view::instance(), None)?;
        let mut studio = Studio::new(&gpu.device, view::RGBA);
        let size = (1280, 800);
        let target = Capture::new(&gpu, size);
        studio.draw(&gpu, target.target(), settings.draw(size));
        return target.save(&gpu, path);
    }
    #[cfg(feature = "desktop")]
    return window::run(settings);
    #[cfg(not(feature = "desktop"))]
    Err(io::Error::other(
        "Use --preview PATH or enable the desktop feature for a live window",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_and_tile_reuse_a_frame_and_preserve_the_last_choice_on_blur() {
        let mut settings = Settings::default();
        settings.form.ui.focus(Some(Light.key()));
        settings.navigate(1, Source::Keyboard);
        assert_eq!(
            (
                settings.prefs.light,
                settings
                    .form
                    .ui
                    .get::<GlassMenu>(Light.key())
                    .unwrap()
                    .preview()
            ),
            (0, 1)
        );
        settings.input(Event::Activate);
        settings.navigate(1, Source::Keyboard);
        settings.input(Event::Focus(false));
        assert_eq!(
            (
                settings.prefs.light,
                settings
                    .form
                    .ui
                    .get::<GlassMenu>(Light.key())
                    .unwrap()
                    .preview()
            ),
            (1, 1)
        );
        assert_eq!(settings.draw((960, 640)).scene.light_degrees, 0.);
        let p = settings.form.ui.bounds(Dispersion.key()).unwrap().center();
        settings.input(Event::Press(p));
        settings.input(Event::Release(p));
        assert!(!settings.prefs.dispersion);
        settings.form.ui.focus(Some(Reset.key()));
        settings.input(Event::Activate);
        assert_eq!(settings.draw((1280, 800)).scene.light_degrees, -34.);
        assert!(settings.prefs.dispersion);
    }

    #[test]
    fn host_can_cancel_pointer_input_and_apply_discrete_actions() {
        let mut settings = Settings::default();
        settings.navigate(1, Source::Keyboard);
        settings.input(Event::Step(1));
        assert_eq!(settings.prefs.background, 1);
        let p = settings.form.ui.bounds(Depth.key()).unwrap().center();
        settings.input(Event::Press(p));
        settings.input(Event::Move(p + Vec2::X * 300.));
        assert_eq!(
            settings
                .form
                .ui
                .get::<GlassSlider>(Depth.key())
                .unwrap()
                .preview(),
            80.
        );
        settings.input(Event::Cancel);
        assert_eq!(
            settings
                .form
                .ui
                .get::<GlassSlider>(Depth.key())
                .unwrap()
                .preview(),
            47.
        );
        settings.form.ui.focus(Some(Reduce.key()));
        settings.input(Event::Activate);
        assert!(
            settings
                .form
                .ui
                .get::<GlassSlider>(Depth.key())
                .unwrap()
                .reduced_motion()
        );
        settings.form.ui.focus(Some(Reset.key()));
        settings.input(Event::Activate);
        assert_eq!(settings.prefs.background, 0);
        assert!(settings.prefs.reduce);
        assert!(!settings.form.ui.step(0.016));
        assert!(settings.draw((960, 640)).is_layered());
    }

    #[test]
    fn captured_slider_crosses_the_menu_without_selecting_a_row() {
        let mut settings = Settings::default();
        let p = settings.form.ui.bounds(Depth.key()).unwrap().center();
        let menu = settings.form.ui.bounds(Light.key()).unwrap().center();
        settings.input(Event::Press(p));
        settings.input(Event::Move(menu));
        assert_eq!(settings.form.ui.captured(), Some(Depth.key()));
        assert_eq!(
            settings
                .form
                .ui
                .get::<GlassSlider>(Depth.key())
                .unwrap()
                .preview(),
            80.
        );
        assert_eq!(
            settings
                .form
                .ui
                .get::<GlassMenu>(Light.key())
                .unwrap()
                .preview(),
            0
        );
        settings.input(Event::Release(menu));
        assert_eq!(settings.prefs.depth, 80.);
        assert_eq!(settings.prefs.light, 0);
        assert_eq!(settings.form.ui.hovered(), Some(Light.key()));
        assert_eq!(settings.form.ui.focused(), None);
        settings.navigate(1, Source::Controller);
        assert_eq!(settings.form.ui.focused(), Some(Background.key()));
    }

    #[test]
    fn rebuild_preserves_focus_and_uncommitted_selection() {
        let mut settings = Settings::default();
        settings.form.ui.focus(Some(Light.key()));
        settings.navigate(1, Source::Controller);
        settings.prefs.frost = 20.;
        settings.sync();

        assert_eq!(settings.form.ui.focused(), Some(Light.key()));
        assert_eq!(settings.form.ui.source(), Some(Source::Controller));
        assert_eq!(
            settings
                .form
                .ui
                .get::<GlassMenu>(Light.key())
                .unwrap()
                .preview(),
            1
        );
        assert_eq!(settings.prefs.light, 0);
        assert_eq!(
            settings.form.ui.get::<Slider>(Frost.key()).unwrap().value(),
            20.
        );
        settings.input(Event::Activate);
        assert_eq!(settings.prefs.light, 1);
    }

    #[test]
    fn host_reset_interrupts_drag_without_replaying_a_commit() {
        let mut settings = Settings::default();
        settings.form.ui.focus(Some(Depth.key()));
        settings.input(Event::Step(1));
        assert_eq!(settings.prefs.depth, 48.);
        let p = settings.form.ui.bounds(Depth.key()).unwrap().center();
        let end = p + Vec2::X * 300.;
        settings.input(Event::Press(p));
        settings.input(Event::Move(end));
        assert_eq!(
            settings
                .form
                .ui
                .get::<GlassSlider>(Depth.key())
                .unwrap()
                .preview(),
            80.
        );
        assert_eq!(settings.prefs.depth, 48.);

        settings.prefs = Preferences::default();
        settings.sync();
        assert_eq!(settings.form.ui.captured(), None);
        let slider = settings.form.ui.get::<GlassSlider>(Depth.key()).unwrap();
        assert!(!slider.pressed());
        assert_eq!(slider.preview(), 47.);
        assert!(
            settings
                .form
                .ui
                .drain()
                .all(|change| change.phase != Phase::Commit)
        );
        settings.input(Event::Release(end));
        assert_eq!(settings.prefs.depth, 47.);
        assert!(settings.form.ui.drain().next().is_none());
    }
}

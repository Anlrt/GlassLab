//! A tiny host application using only Glass Lab's public API.
//! cargo run --release --example controls
//! cargo run --release --no-default-features --features drawing --example controls -- --preview controls.png
//! The winit adapter is optional. This file also renders without a window.
#![cfg_attr(
    all(windows, feature = "desktop", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use glass_lab::{
    Profile,
    controls::{
        Event, GlassButton, GlassMenu, GlassPanel, GlassSlider, GlassSwitch, GlassTile,
        SegmentedControl, Slider, paint_controls,
    },
    optics::{Color, Rect, Shape, Vec2},
    routing::{Router, Target},
    view::{self, Capture, Composition, Drawing, Gpu, Ink, Size, Studio},
};
use std::io;

#[cfg(any(feature = "desktop", test))]
use glass_lab::routing::{Direction, Source};

#[cfg(feature = "desktop")]
#[path = "controls/window.rs"]
mod window;

// All seven hit areas use the panel's local coordinate space.
const PANEL: Vec2 = Vec2::new(824., 480.);
const TRACKS: [Rect; 7] = [
    Rect::new(40., 96., 472., 50.),
    Rect::new(40., 211., 472., 52.),
    Rect::new(40., 330., 472., 22.),
    Rect::new(418., 400., 90., 32.),
    Rect::new(401., 27., 111., 44.),
    Rect::new(576., 86., 214., 236.),
    Rect::new(578., 354., 210., 78.),
];

fn layout(size: Size) -> (f32, Rect) {
    let px = Vec2::new(size.0 as f32, size.1 as f32);
    let scale = (px / (PANEL + Vec2::new(96., 96.))).min_element();
    (scale, Rect::centered(px / scale * 0.5, PANEL))
}

struct Settings {
    background: SegmentedControl<'static>,
    depth: GlassSlider,
    frost: Slider,
    reduce: GlassSwitch,
    reset: GlassButton<'static>,
    light: GlassMenu<'static>,
    dispersion: GlassTile<'static>,
    router: Router<usize>,
    scene: Composition,
}

impl Default for Settings {
    fn default() -> Self {
        let mut settings = Self {
            background: SegmentedControl::new(&["Aurora", "Sunset", "Grid"], 0),
            depth: GlassSlider::new(47.).range(1.0..=80.).increment(1.),
            frost: Slider::new(13.)
                .range(0.0..=40.)
                .increment(1.)
                .accent(0x99ccff),
            reduce: GlassSwitch::new(false),
            reset: GlassButton::new("Reset").accent(0xa6fff0),
            light: GlassMenu::new(&["−34°", "0°", "+45°", "+90°"], 0),
            dispersion: GlassTile::new("Dispersion", true).status("Off", "On"),
            router: Router::default(),
            scene: Composition::new((1, 1), 1.),
        };
        settings.targets();
        settings
    }
}

impl Settings {
    // Keep press allocations fixed. Thumb lenses can extend beyond the tracks.
    fn targets(&mut self) {
        let track = |i| Target::new(i, TRACKS[i]);
        let pill = |i| track(i).shape(Shape::Capsule);
        let segment = self
            .background
            .track(TRACKS[0])
            .lens(self.background.motion());
        let events = self.router.update([
            pill(0).lens(segment).enabled(self.background.enabled()),
            track(1)
                .lens(self.depth.thumb(TRACKS[1]))
                .enabled(self.depth.enabled()),
            track(2)
                .lens(self.frost.thumb(TRACKS[2]))
                .enabled(self.frost.enabled()),
            pill(3)
                .lens(self.reduce.thumb(TRACKS[3]))
                .enabled(self.reduce.enabled()),
            pill(4).click().enabled(self.reset.enabled()),
            track(5).click().enabled(self.light.enabled()),
            pill(6).click().enabled(self.dispersion.enabled()),
        ]);
        self.deliver(events);
    }

    fn sync_motion(&mut self) {
        let reduced = self.reduce.value();
        self.reduce.set_reduced_motion(reduced);
        self.depth.set_reduced_motion(reduced);
        self.frost.set_reduced_motion(reduced);
        self.background.set_reduced_motion(reduced);
        self.reset.set_reduced_motion(reduced);
        self.light.set_reduced_motion(reduced);
        self.dispersion.set_reduced_motion(reduced);
    }

    fn send(&mut self, i: usize, event: Event) {
        let r = TRACKS[i];
        match i {
            0 => {
                self.background.interact(r, event);
            }
            1 => {
                self.depth.interact(r, event);
            }
            2 => {
                self.frost.interact(r, event);
            }
            3 => {
                if self.reduce.interact(r, event).is_some() {
                    self.sync_motion();
                }
            }
            4 => {
                if self.reset.interact(r, event).is_some() {
                    self.background.set_value(0);
                    self.depth.set_value(47.);
                    self.frost.set_value(13.);
                    self.light.set_value(0);
                    self.dispersion.set_value(true);
                    // Keep the user's motion preference.
                }
            }
            5 => {
                self.light.interact(r, event);
            }
            6 => {
                self.dispersion.interact(r, event);
            }
            _ => unreachable!(),
        }
    }

    fn deliver(&mut self, events: Vec<(usize, Event)>) {
        for (i, event) in events {
            self.send(i, event);
        }
    }

    fn focus(&mut self, next: Option<usize>) {
        let events = self.router.focus(next);
        self.deliver(events);
    }

    // A keyboard or controller adapter supplies the same logical actions.
    #[cfg(any(feature = "desktop", test))]
    fn navigate(&mut self, direction: i32, source: Source) {
        // Walk the menu vertically. Leave at either end of the list.
        let events = if self.light.focused()
            && (0..4).contains(&(self.light.preview() as i32 + direction))
        {
            self.router.action(Event::Step(direction), source, false)
        } else {
            let way = if direction < 0 {
                Direction::Previous
            } else {
                Direction::Next
            };
            self.router.navigate(way, source)
        };
        self.deliver(events);
    }

    fn input(&mut self, event: Event) {
        if event.position().is_some() {
            self.targets();
        }
        let events = self.router.route(event);
        self.deliver(events);
    }

    fn step(&mut self, dt: f32) -> bool {
        self.background.step(dt)
            | self.depth.step(dt)
            | self.frost.step(dt)
            | self.reduce.step(dt)
            | self.reset.step(dt)
            | self.light.step(dt)
            | self.dispersion.step(dt)
    }

    fn draw(&mut self, size: Size) -> &Drawing {
        let (scale, rect) = layout(size);
        let scene = &mut self.scene;
        scene.reset(size, scale);
        scene.set_light_angle([-34., 0., 45., 90.][self.light.value()]);
        let mut material = Profile::matte().material();
        material.depth = 1. + 79. * self.depth.fraction();
        material.frost = 40. * self.frost.fraction();
        material.dispersion = 0.62 * self.dispersion.position().clamp(0., 1.);
        material.dim = 0.31;
        material.tint = Some(Color::hex(0x091830).with_alpha(0.52));
        let panel = GlassPanel::new().radius(46.).material(material);
        panel.draw(&mut scene.root(), rect, |ui| {
            ui.content(|c| {
                let white = Ink(0xf4faff, 1.);
                let soft = Ink(0xc0d4ef, 1.);
                c.text("Glass settings", [40., 48.], 30., white, true, 0.);
                c.fill(Rect::new(549., 38., 1., 404.), 0., Ink(0xbedfff, 0.18));
                c.text("Light angle", [597., 49.], 21., white, true, 0.);
                c.text("Depth", [41., 183.], 19., white, true, 0.);
                c.text("Blur", [41., 301.], 19., white, true, 0.);
                c.text(
                    &format!("{:.0} pt", self.depth.preview()),
                    [511., 183.],
                    18.,
                    Ink(0x99ffed, 1.),
                    true,
                    1.,
                );
                c.text(
                    &format!("{:.0} pt", self.frost.preview()),
                    [511., 301.],
                    18.,
                    Ink(0x99ccff, 1.),
                    true,
                    1.,
                );
                c.fill(Rect::new(40., 377., 472., 1.), 0., Ink(0xbedfff, 0.18));
                c.text("Reduce motion", [41., 416.], 19., white, true, 0.);
                c.text(
                    if self.reduce.value() { "On" } else { "Off" },
                    [391., 416.],
                    16.,
                    soft,
                    false,
                    1.,
                );
            });
            paint_controls(
                ui,
                &[
                    (&self.background, TRACKS[0]),
                    (&self.depth, TRACKS[1]),
                    (&self.frost, TRACKS[2]),
                    (&self.reduce, TRACKS[3]),
                    (&self.reset, TRACKS[4]),
                    (&self.light, TRACKS[5]),
                    (&self.dispersion, TRACKS[6]),
                ],
            );
        });
        debug_assert_eq!(scene.pass_count(), 2);
        scene.set_backdrop(self.background.preview() as u32);
        scene.drawing()
    }
}

fn main() -> io::Result<()> {
    let mut settings = Settings::default();
    let mut args = std::env::args_os().skip(1);
    let mut path = None;
    while let Some(arg) = args.next() {
        if arg == "--reduced-motion" {
            if !settings.reduce.value() {
                settings.focus(Some(3));
                settings.input(Event::Activate);
                settings.focus(None);
            }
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
        settings.step(0.);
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
        let mut ui = Settings::default();
        ui.focus(Some(5));
        ui.navigate(1, Source::Keyboard);
        assert_eq!((ui.light.value(), ui.light.preview()), (0, 1));
        ui.input(Event::Activate);
        ui.navigate(1, Source::Keyboard);
        ui.input(Event::Focus(false));
        assert_eq!((ui.light.value(), ui.light.preview()), (1, 1));
        assert_eq!(ui.draw((960, 640)).scene.light_degrees, 0.);
        let p = TRACKS[6].center();
        ui.input(Event::Press(p));
        ui.input(Event::Release(p));
        assert!(!ui.dispersion.value());
        ui.focus(Some(4));
        ui.input(Event::Activate);
        assert_eq!(ui.draw((1280, 800)).scene.light_degrees, -34.);
        assert!(ui.dispersion.value());
    }

    #[test]
    fn host_can_cancel_pointer_input_and_apply_discrete_actions() {
        let mut ui = Settings::default();
        ui.navigate(1, Source::Keyboard);
        ui.input(Event::Step(1));
        assert_eq!(ui.background.value(), 1);
        let p = TRACKS[1].center();
        ui.input(Event::Press(p));
        ui.input(Event::Move(p + Vec2::X * 300.));
        assert_eq!(ui.depth.preview(), 80.);
        ui.input(Event::Cancel);
        assert_eq!(ui.depth.preview(), 47.);
        ui.focus(Some(3));
        ui.input(Event::Activate);
        assert!(ui.depth.reduced_motion());
        ui.focus(Some(4));
        ui.input(Event::Activate);
        assert_eq!(ui.background.value(), 0);
        assert!(ui.reduce.value());
        assert!(!ui.step(0.016));
        assert!(ui.draw((960, 640)).is_layered());
    }

    #[test]
    fn captured_slider_crosses_the_menu_without_selecting_a_row() {
        let mut ui = Settings::default();
        ui.input(Event::Press(TRACKS[1].center()));
        ui.input(Event::Move(TRACKS[5].center()));
        assert_eq!(ui.router.captured(), Some(1));
        assert_eq!(ui.depth.preview(), 80.);
        assert_eq!(ui.light.preview(), 0);
        ui.input(Event::Release(TRACKS[5].center()));
        assert_eq!(ui.depth.value(), 80.);
        assert_eq!(ui.light.value(), 0);
        assert_eq!(ui.router.hovered(), Some(5));
        assert_eq!(ui.router.focused(), None);
        ui.navigate(1, Source::Controller);
        assert_eq!(ui.router.focused(), Some(0));
    }
}

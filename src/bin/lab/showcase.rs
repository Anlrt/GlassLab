//! An interactive composition made entirely with public Glass Lab primitives.
//! The lab owns the clock, the hit targets and the animated background.
use super::{
    draw::{MINT, SOFT, WHITE, box_at},
    model::{Hit, Lab, Layout},
    pad::Action,
};
use glass_lab::{
    Profile,
    fluid::Droplet,
    optics::{Animated, Color, Glass, Material, Rect, Shape, Spring, Vec2},
    view::{Composition, Ink, Size},
};
use std::f32::consts::TAU;

pub const INDEX: usize = 5;
const WIDTH: f32 = 846.;
const RAIL: f32 = 366.;
const TRAVEL: f32 = 424.;
const COLORS: [[u32; 3]; 3] = [
    [0x62ffe7, 0x739aff, 0xd695ff],
    [0xffda73, 0xff975e, 0xff77bc],
    [0xadffd4, 0x25dabe, 0x509cff],
];

pub struct State {
    pub palette: u32,
    pub seconds: f64,
    pub position: Animated,
    selection: Animated,
    drop: Droplet,
    manual: bool,
    pub previous_auto: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            palette: 0,
            seconds: 0.,
            manual: false,
            previous_auto: false,
            position: Animated::new(0.5, Spring::INTERACTIVE),
            selection: Animated::new(0., Spring::SNAPPY),
            drop: Droplet::default(),
        }
    }
}

impl State {
    pub fn reset(&mut self) {
        *self = Self {
            previous_auto: self.previous_auto,
            ..Default::default()
        };
    }

    pub fn select(&mut self, n: u32) {
        self.palette = n % 3;
        self.selection
            .animate_to(self.palette as f32, Spring::new(0.39, 0.13));
    }
    pub fn set(&mut self, t: f32) {
        self.manual = true;
        self.position
            .animate_to(t.clamp(0., 1.), Spring::INTERACTIVE);
    }
    pub fn step(&mut self, dt: f32, running: bool, held: bool) -> bool {
        if running {
            self.seconds = (self.seconds + f64::from(dt)) % 48.;
            if !self.manual {
                self.position
                    .animate_to(sweep(self.seconds as f32), Spring::INTERACTIVE);
            }
        }
        let moving = self.position.step(dt) | self.selection.step(dt);
        let speed = Vec2::X * self.position.velocity * TRAVEL;
        moving
            | self
                .drop
                .step(dt, Vec2::new(76., 66.), speed, held as u8 as f32)
            | running
    }
    pub fn resume_sweep(&mut self) {
        self.manual = false;
    }
}

fn sweep(t: f32) -> f32 {
    0.5 + 0.43 * (t * (TAU / 8.)).sin()
}

fn origin(l: Layout) -> Vec2 {
    Vec2::new((l.w - WIDTH) * 0.5, l.h * 0.5 + 106.)
}

fn rail(l: Layout) -> Rect {
    let p = origin(l);
    Rect::new(p.x + RAIL, p.y + 79., TRAVEL, 80.)
}

impl Lab {
    pub fn showcase_press(&mut self) {
        let r = rail(self.layout);
        let amount = self.show.position.value;
        let delta = self.cursor.x - r.x - amount * r.width;
        let grab = if delta.abs() < 36. { delta } else { 0. };
        self.frozen = false;
        self.drag = Some((Hit::Seek, Vec2::new(r.x + grab, r.width)));
        self.show.set((self.cursor.x - r.x - grab) / r.width);
    }

    pub fn showcase_command(&mut self, a: Action) -> bool {
        use Action::*;
        let value = self.show.position.target;
        let palette = self.show.palette;
        match a {
            Left | Right => {
                self.frozen = false;
                self.show.set(value + if a == Left { -0.05 } else { 0.05 });
            }
            Move(x, _) if !self.frozen && x.abs() > 0.08 => self.show.set(value + x * 0.015),
            Up => self.activate(Hit::Palette((palette + 2) % 3)),
            Down | Confirm => self.activate(Hit::Palette((palette + 1) % 3)),
            _ => return false,
        }
        true
    }

    pub fn composition(&mut self) -> Composition {
        let l = self.layout;
        let p = origin(l);
        for i in 0..3 {
            self.targets.push((
                box_at(p.x + 164. + i as f32 * 61., p.y + 119., 58., 58.),
                Hit::Palette(i),
            ));
        }
        let mut r = rail(l);
        r.x -= 36.;
        r.width += 72.;
        self.targets.push((r, Hit::Seek));
        let mut scene = design(
            l,
            &self.show,
            self.profile,
            self.layered,
            self.show.seconds as f32,
        );
        scene.set_light_angle(self.light.value);
        scene
    }
}

pub fn sample(size: Size, seconds: f32, moving_glass: bool) -> Composition {
    let mut state = State::default();
    if moving_glass {
        state.seconds = seconds.into();
        state.position.snap(sweep(seconds));
    }
    design(Layout::new(size), &state, Profile::default(), true, seconds)
}

fn design(l: Layout, state: &State, profile: Profile, layered: bool, time: f32) -> Composition {
    let t = state.seconds as f32 * (TAU / 48.);
    let amount = state.position.value.clamp(0., 1.);
    let palette = state.palette as usize;
    let accent = Ink(COLORS[palette][0], 1.);
    let mut frame = Composition::new(l.size, l.scale);
    let mut root = frame.root();
    let center = Vec2::new(l.w * 0.5, l.h * 0.5 - 117.);
    let mut crystal = profile.material();
    crystal.depth *= 1.24;
    crystal.shadow.opacity = 0.22;
    let bubble =
        |x: f32, y: f32, r: f32| Glass::new(box_at(x, y, r * 2., r * 2.)).material(crystal);
    root.group(center, |g| {
        let x = (amount - 0.5) * 560.;
        let y = 18. * (t * 7.).sin();
        let delta = 192. + 39. * (t * 8.).cos();
        let hero = state.drop.apply(bubble(x, y, 143.));
        g.fuse(
            44.,
            0,
            [
                hero,
                bubble(x - delta * 0.94, y + 71., 53.),
                bubble(x + delta * 0.86, y - 70., 39.),
            ],
        );
        g.glass(bubble(x + 238., y + 6. + 25. * (t * 9.).sin(), 20.));
        g.glass(bubble(x - 283., y - 48. + 34. * (t * 8.).cos(), 26.));
    });

    let mut matte = Profile::matte().material();
    matte.frost = 22.;
    matte.depth = 34.;
    matte.dim = 0.32;
    matte.tint = Some(Color::hex(0x0b1630).with_alpha(0.48));
    let p = origin(l);
    let panel = Glass::new(Rect::new(p.x, p.y, WIDTH, 194.))
        .shape(Shape::Rounded(52.))
        .material(matte);
    root.surface(panel, |deck| {
        deck.content(|c| {
            c.text(
                ["Аврора", "Закат", "Прилив"][palette],
                [42., 51.],
                32.,
                WHITE,
                true,
                0.,
            );
            c.text("Палитра", [43., 118.], 18., SOFT, false, 0.);
            c.fill(Rect::new(131., 88., 188., 62.), 31., Ink(0x030916, 0.46));
            for (i, colors) in COLORS.iter().enumerate() {
                let x = 164. + i as f32 * 61.;
                c.dot(x, 119., 18., Ink(colors[2], 1.));
                c.dot(x - 3., 116., 13., Ink(colors[1], 1.));
                c.dot(x - 6., 113., 8., Ink(colors[0], 1.));
            }
            c.text("Положение", [RAIL, 53.], 20., SOFT, true, 0.);
            c.fill(
                Rect::new(RAIL - 2., 113., TRAVEL + 4., 12.),
                6.,
                Ink(0x030917, 0.52),
            );
            // The ticks, two-colour rail and swatches are real substrate.
            // Their refracted images are produced by the nested lenses.
            c.fill(
                Rect::new(RAIL - 2., 113., TRAVEL * amount + 4., 12.),
                6.,
                accent,
            );
            for i in 0..=40 {
                let x = RAIL + i as f32 * TRAVEL / 40.;
                let h = if i % 5 == 0 { 14. } else { 6. };
                c.fill(Rect::new(x - 0.8, 142., 1.6, h), 0.8, Ink(0xd0eeff, 0.49));
            }
        });
        let focus = state.selection.value * 61. + 164.;
        let x = RAIL + TRAVEL * amount;
        if layered {
            let mut clear = Material::clear();
            clear.depth = 22.;
            clear.specular = 0.62;
            clear.dispersion = 0.48;
            clear.shadow.blur = 6.;
            clear.shadow.offset_y = 3.;
            deck.glass(Glass::new(box_at(focus, 119., 64., 64.)).material(clear));
            deck.surface(
                state
                    .drop
                    .apply(Glass::new(box_at(x, 119., 76., 66.)).material(clear)),
                |lens| {
                    lens.content(|c| {
                        for dx in [-4., 4.] {
                            c.fill(Rect::new(37. + dx, 25., 2., 16.), 1., Ink(0xffffff, 0.94));
                        }
                    });
                },
            );
            let mut chip = clear;
            chip.tint = Some(Color::hex(0x132445).with_alpha(0.30));
            deck.glass(Glass::new(box_at(751., 54., 94., 46.)).material(chip));
        } else {
            deck.content(|c| {
                c.outline(box_at(focus, 119., 52., 52.), 26., 2.5, WHITE);
                c.dot(x, 119., 18., WHITE);
            });
        }
        deck.content(|c| {
            c.text(
                &format!("{:.0} %", amount * 100.),
                [751., 53.],
                19.,
                WHITE,
                true,
                0.5,
            );
            // This small independent foreground animation never dirties the glass below.
            for i in 0..7 {
                let h = 5. + 17. * (0.5 + 0.5 * (time * (TAU * 31. / 48.) + i as f32 * 1.31).sin());
                c.fill(box_at(259. + i as f32 * 8., 53., 4., h), 2., MINT);
            }
        });
    });
    frame
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controller_and_pause_preserve_the_host_clock_and_scene() {
        let mut lab = Lab::new((1280, 720));
        lab.extended_nav = true;
        lab.activate(Hit::Tab(INDEX));
        assert!(lab.playing());
        lab.update(0.1);
        lab.command(Action::Up);
        assert_eq!(lab.show.palette, 2);
        lab.command(Action::Confirm);
        assert_eq!(lab.show.palette, 0);
        lab.command(Action::Left);
        assert!(lab.show.manual);
        lab.activate(Hit::Auto);
        let t = lab.show.seconds;
        assert!(!lab.update(0.1));
        assert_eq!(lab.show.seconds, t);
        lab.command(Action::Step);
        assert!((lab.show.seconds - t - 1. / 60.).abs() < 1e-6);
        lab.activate(Hit::Auto);
        assert!(!lab.show.manual);
        lab.activate(Hit::Tab(0));
        assert!(!lab.playing());
    }

    #[test]
    fn track_uses_local_offsets_with_or_without_lab_controls() {
        for size in [(1920, 1080), (3840, 2160), (800, 800)] {
            let mut lab = Lab::new(size);
            lab.activate(Hit::Tab(INDEX));
            let r = rail(lab.layout);
            for hidden in [false, true] {
                lab.hidden = hidden;
                lab.show.reset();
                let _ = lab.draw("test");
                let center = r.center();
                assert_eq!(lab.hit(center), Some(Hit::Seek));
                lab.move_to(center + Vec2::X * 20.);
                lab.press();
                assert_eq!(lab.show.position.target, 0.5);
                lab.move_to(center + Vec2::X * 500.);
                assert_eq!(lab.show.position.target, 1.);
                lab.move_to(center - Vec2::X * 500.);
                lab.release();
                assert_eq!(lab.show.position.target, 0.);
                assert!(lab.drag.is_none());
            }
        }
    }
}

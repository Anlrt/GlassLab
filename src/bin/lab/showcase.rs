//! An interactive composition made entirely with public Glass Lab primitives.
//! The lab owns the clock, the hit targets and the animated background.
use super::{
    draw::{MINT, SOFT, WHITE, box_at},
    model::{Hit, Lab, Layout},
    pad::Action,
};
use glass_lab::{
    Profile,
    controls::{Event, GlassPanel, GlassSlider, Paint, Surface},
    fluid::Droplet,
    optics::{Animated, Appearance, Color, Glass, GlassRole, Material, Rect, Shape, Spring, Vec2},
    ui::{Node, Phase, Ui, Value},
    view::{Composition, Ink, Size},
};
use std::f32::consts::TAU;

pub const INDEX: usize = 5;
const WIDTH: f32 = 846.;
const RAIL: f32 = 366.;
const TRAVEL: f32 = 424.;
const THUMB: Vec2 = Vec2::splat(76.);
const RAIL_Y: f32 = 119.;
const TRACK: Rect = Rect::new(RAIL, RAIL_Y - 40., TRAVEL, 80.);
const RAIL_HEIGHT: f32 = THUMB.y * 0.75;
const HERO_MOTION_SIZE: Vec2 = Vec2::new(76., 66.);
const PALETTE_STEP: f32 = 61.;
const COLORS: [[u32; 3]; 3] = [
    [0x62ffe7, 0x739aff, 0xd695ff],
    [0xffda73, 0xff975e, 0xff77bc],
    [0xadffd4, 0x25dabe, 0x509cff],
];

pub struct State {
    pub palette: u32,
    pub seconds: f64,
    ui: Ui<'static, Hit>,
    position: f32,
    selection: Animated,
    drop: Droplet,
    swatch: Droplet,
    manual: bool,
    pub previous_auto: bool,
}

impl Default for State {
    fn default() -> Self {
        Self::new(0.5)
    }
}

impl State {
    fn new(position: f32) -> Self {
        let mut state = Self {
            palette: 0,
            seconds: 0.,
            manual: false,
            previous_auto: false,
            ui: Ui::default(),
            position,
            selection: Animated::new(0., Spring::SNAPPY),
            drop: Droplet::default(),
            swatch: Droplet::default(),
        };
        state.sync();
        state
    }

    fn sync(&mut self) {
        // The travelling lens supplies the swatches' visual feedback.
        let swatches = (0..COLORS.len() as u32).map(|i| {
            let rect = box_at(164. + i as f32 * PALETTE_STEP, RAIL_Y, 58., 58.);
            Node::new(Hit::Palette(i), rect, Surface::flat().responsive(false))
        });
        let slider = GlassSlider::new(self.position)
            .thumb_size(THUMB)
            .track_height(RAIL_HEIGHT)
            .accent(COLORS[self.palette as usize][0]);
        self.ui
            .sync(swatches.chain([Node::new(Hit::Seek, TRACK, slider)]), false);
    }

    pub fn slider(&self) -> &GlassSlider {
        self.ui.get(Hit::Seek).expect("position slider")
    }

    // The lab picks and captures across the scene, including the extended
    // endpoints. Forward each captured event once in panel coordinates.
    fn send(&mut self, hit: Hit, event: Event) {
        self.ui.send(hit, event);
        let mut restyle = false;
        for change in self.ui.drain() {
            match (change.phase, change.key, change.value) {
                (Phase::Commit, Hit::Seek, Value::Number(v)) => self.position = v,
                (Phase::Commit, Hit::Palette(i), Value::Action) => {
                    self.palette = i;
                    self.selection.animate_to(i as f32, Spring::new(0.34, 0.18));
                    restyle = true;
                }
                _ => {}
            }
        }
        if restyle {
            self.sync();
        }
    }

    fn action(&mut self, hit: Hit, event: Event) {
        self.ui.focus(Some(hit));
        self.send(hit, event);
        self.ui.focus(None);
    }

    fn set_position(&mut self, value: f32) {
        let value = value.clamp(0., 1.);
        if self.ui.set_value(Hit::Seek, Value::Number(value)) {
            self.position = value;
        }
    }

    pub fn reset(&mut self) {
        *self = Self {
            previous_auto: self.previous_auto,
            ..Default::default()
        };
    }

    pub fn select(&mut self, n: u32) {
        self.action(Hit::Palette(n % COLORS.len() as u32), Event::Activate);
    }

    fn flat_handle(&self, rail: Rect) -> Rect {
        GlassSlider::thumb_rect(rail, THUMB, self.slider().fraction())
    }

    pub fn step(&mut self, dt: f32, running: bool, held: bool) -> bool {
        if running {
            self.seconds = (self.seconds + f64::from(dt)) % 48.;
            if !self.manual && !self.slider().pressed() {
                self.set_position(sweep(self.seconds as f32));
            }
        }
        let moving = self.ui.step(dt) | self.selection.step(dt);
        let speed = Vec2::X * self.slider().velocity() * TRAVEL;
        let pressure = held as u8 as f32;
        let palette_speed = Vec2::X * self.selection.velocity * PALETTE_STEP;
        moving
            | self.drop.step(dt, HERO_MOTION_SIZE, speed, pressure)
            | self.swatch.step(dt, Vec2::splat(64.), palette_speed, 0.)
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
    Rect::new(p.x + TRACK.x, p.y + TRACK.y, TRACK.width, TRACK.height)
}

impl Lab {
    pub fn showcase_press(&mut self) {
        // Accept the lab's extra margin while mapping to the real endpoints.
        let mut p = self.cursor - origin(self.layout);
        p.x = p.x.clamp(TRACK.x, TRACK.x + TRACK.width);
        self.show.send(Hit::Seek, Event::Press(p));
        if self.show.slider().pressed() {
            self.drag = Some((Hit::Seek, Vec2::ZERO));
            self.show.manual = true;
        }
        self.frozen = false;
    }

    pub fn showcase_move(&mut self, p: Vec2) {
        self.show
            .send(Hit::Seek, Event::Move(p - origin(self.layout)));
    }

    pub fn showcase_release(&mut self) {
        self.show
            .send(Hit::Seek, Event::Release(self.cursor - origin(self.layout)));
    }

    pub fn showcase_cancel(&mut self) {
        self.show.send(Hit::Seek, Event::Cancel);
    }

    pub fn showcase_command(&mut self, a: Action) -> bool {
        use Action::*;
        let palette = self.show.palette;
        match a {
            Left | Right => {
                self.frozen = false;
                self.show.manual = true;
                if !self.show.slider().pressed() {
                    self.show
                        .action(Hit::Seek, Event::Step(if a == Left { -1 } else { 1 }));
                }
            }
            Move(x, _) if !self.frozen && x.abs() > 0.08 && !self.show.slider().pressed() => {
                self.show.manual = true;
                self.show.set_position(self.show.position + x * 0.015);
            }
            Up => self.activate(Hit::Palette((palette + 2) % 3)),
            Down | Confirm => self.activate(Hit::Palette((palette + 1) % 3)),
            _ => return false,
        }
        true
    }

    pub fn composition(&mut self) -> Composition {
        let l = self.layout;
        let p = origin(l);
        for i in 0..COLORS.len() as u32 {
            let hit = Hit::Palette(i);
            let mut r = self.show.ui.bounds(hit).unwrap();
            r.x += p.x;
            r.y += p.y;
            self.targets.push((r, hit));
        }
        let mut r = rail(l);
        r.x -= 50.;
        r.width += 100.;
        self.targets.push((r, Hit::Seek));
        let mut scene = design(
            l,
            &self.show,
            self.profile,
            self.layered,
            self.show.seconds as f32,
            self.appearance,
        );
        scene.set_light_angle(self.light.value);
        scene
    }
}

pub fn sample(size: Size, seconds: f32, moving_glass: bool) -> Composition {
    let state = if moving_glass {
        State {
            seconds: seconds.into(),
            ..State::new(sweep(seconds))
        }
    } else {
        State::default()
    };
    design(
        Layout::new(size),
        &state,
        Profile::default(),
        true,
        seconds,
        Appearance::default(),
    )
}

fn design(
    l: Layout,
    state: &State,
    profile: Profile,
    layered: bool,
    time: f32,
    appearance: Appearance,
) -> Composition {
    let t = state.seconds as f32 * (TAU / 48.);
    let amount = state.slider().fraction();
    let palette = state.palette as usize;
    let mut frame = Composition::new(l.size, l.scale);
    frame.set_appearance(appearance);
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

    let p = origin(l);
    let panel = GlassPanel::new()
        .shape(Shape::Continuous(62.))
        .material(Material::panel());
    panel.draw(&mut root, Rect::new(p.x, p.y, WIDTH, 194.), |deck| {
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
                let x = 164. + i as f32 * PALETTE_STEP;
                c.dot(x, 119., 18., Ink(colors[2], 1.));
                c.dot(x - 3., 116., 13., Ink(colors[1], 1.));
                c.dot(x - 6., 113., 8., Ink(colors[0], 1.));
            }
            c.text("Положение", [RAIL, 49.], 20., SOFT, true, 0.);
            // Draw the track beside the swatches, then share a single upper
            // optical pass between the two lenses and the value chip.
            state.slider().paint_base(c, TRACK);
            let ticks_y = RAIL_Y + THUMB.y * 0.5 + 9.;
            for i in 0..=40 {
                let x = RAIL + i as f32 * TRAVEL / 40.;
                let h = if i % 5 == 0 { 10. } else { 5. };
                c.fill(
                    Rect::new(x - 0.8, ticks_y, 1.6, h),
                    0.8,
                    Ink(0xd0eeff, 0.49),
                );
            }
        });
        let focus = state.selection.value * PALETTE_STEP + 164.;
        if layered {
            let mut clear = Material::lens();
            clear.depth = 22.;
            clear.specular = 0.62;
            clear.dispersion = 0.48;
            clear.shadow.blur = 6.;
            clear.shadow.offset_y = 3.;
            let swatch = Glass::new(box_at(focus, 119., 64., 64.)).material(clear);
            deck.glass(state.swatch.apply(swatch).role(GlassRole::Overlay));
            deck.glass(state.slider().thumb(TRACK));
            let mut chip = clear;
            chip.tint = Some(Color::hex(0x132445).with_alpha(0.30));
            deck.glass(Glass::new(box_at(751., 50., 94., 42.)).material(chip));
        } else {
            deck.content(|c| {
                c.outline(box_at(focus, 119., 52., 52.), 26., 2.5, WHITE);
                let handle = state.flat_handle(TRACK);
                let center = handle.center();
                c.dot(center.x, center.y, handle.width * 0.5, WHITE);
            });
        }
        deck.content(|c| {
            c.text(
                &format!("{:.0} %", amount * 100.),
                [751., 49.],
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
    use glass_lab::controls::GlassSwitch;

    fn handle(state: &State, rail: Rect, layered: bool) -> Glass {
        if layered {
            state.slider().thumb(rail)
        } else {
            Glass::new(state.flat_handle(rail))
        }
    }

    #[test]
    fn resting_handle_is_round_and_matches_the_toggle_proportions() {
        let layout = Layout::new((1920, 1080));
        let ratio =
            layout.track().height / GlassSwitch::new(false).thumb_rect(layout.track()).height;
        for value in [0., 0.5, 1.] {
            let state = State::new(value);
            for layered in [false, true] {
                let handle = handle(&state, rail(layout), layered);
                assert_eq!(handle.rect.width, handle.rect.height);
                assert!((RAIL_HEIGHT / handle.rect.height - ratio).abs() < 0.01);
            }
        }
    }

    #[test]
    fn glass_and_flat_handles_stay_flush_at_both_ends_even_while_pressed() {
        let track = TRACK;
        for value in [0., 1.] {
            let mut state = State::new(value);
            let p = state.slider().thumb(track).rect.center() + Vec2::X * (THUMB.x * 0.35);
            state.send(Hit::Seek, Event::Press(p));
            assert!(state.slider().pressed());
            for _ in 0..36 {
                state.step(1. / 120., false, true);
                for layered in [false, true] {
                    let handle = handle(&state, track, layered);
                    let offset = Vec2::X * (value - 0.5) * handle.rect.width;
                    let edge = handle.rect.center().x + handle.world_offset(offset).x;
                    assert!((edge - (track.x + track.width * value)).abs() < 0.001);
                }
            }
        }
    }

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
    fn held_thumb_keeps_its_anchor_and_rebounds_without_moving_the_value() {
        let mut lab = Lab::new((1920, 1080));
        lab.activate(Hit::Tab(INDEX));
        let track = rail(lab.layout);
        let center = track.center();
        let resting = lab.show.slider().thumb(track);
        let _ = lab.draw("test");
        lab.move_to(center + Vec2::X * 37.);
        lab.press();
        assert_eq!(lab.show.slider().preview(), 0.5);
        for _ in 0..60 {
            lab.update(1. / 120.);
        }
        let expanded = lab.show.slider().thumb(track);
        assert!(expanded.rect.width > THUMB.x * 1.08);
        assert!(expanded.strain().x > 0.);
        assert_eq!(lab.show.slider().fraction(), 0.5);
        lab.release();
        assert_eq!(lab.show.slider().thumb(track).rect, expanded.rect);
        for _ in 0..180 {
            lab.update(1. / 120.);
        }
        let settled = lab.show.slider().thumb(track);
        assert_eq!(settled.rect, resting.rect);
        assert_eq!(settled.strain(), Vec2::ZERO);
        assert_eq!(settled.world_offset(Vec2::ZERO), Vec2::ZERO);
        assert_eq!(lab.show.slider().fraction(), 0.5);
    }

    #[test]
    fn palette_lens_keeps_momentum_across_a_reversal_and_settles() {
        let mut state = State::default();
        state.select(2);
        for _ in 0..8 {
            state.step(1. / 120., false, false);
        }
        let before = state.selection;
        assert!(state.swatch.sample().flow.x > 0.);
        state.select(0);
        assert_eq!(state.selection.value, before.value);
        assert_eq!(state.selection.velocity, before.velocity);
        for _ in 0..180 {
            state.step(1. / 120., false, false);
        }
        assert!(!state.step(1. / 120., false, false));
        assert_eq!(state.selection.value, 0.);
        assert_eq!(state.swatch.sample(), Default::default());
    }

    #[test]
    fn palette_rebuild_keeps_drag_and_commits_only_on_release() {
        let mut lab = Lab::new((1280, 720));
        lab.activate(Hit::Tab(INDEX));
        let _ = lab.composition();
        let track = rail(lab.layout);
        lab.move_to(track.center());
        lab.press();
        lab.move_to(track.center() + Vec2::X * TRAVEL);
        lab.command(Action::Down);
        assert_eq!(lab.show.palette, 1);
        assert!(lab.show.slider().pressed());
        assert_eq!(lab.show.slider().preview(), 1.);
        assert_eq!(lab.show.position, 0.5);
        lab.release();
        assert_eq!(lab.show.position, 1.);
        lab.command(Action::Up);
        assert_eq!(lab.show.slider().value(), 1.);
        assert!(lab.show.ui.drain().next().is_none());
    }

    #[test]
    fn leaving_layers_cancels_the_preview_and_keeps_a_shared_optical_pass() {
        let mut lab = Lab::new((1920, 1080));
        lab.activate(Hit::Tab(INDEX));
        lab.layered = true;
        assert_eq!(lab.composition().pass_count(), 2);
        let center = rail(lab.layout).center();
        lab.move_to(center);
        lab.press();
        lab.move_to(center + Vec2::X * TRAVEL);
        assert_eq!(lab.show.slider().preview(), 1.);
        assert_eq!(lab.show.slider().value(), 0.5);
        lab.activate(Hit::Tab(0));
        assert!(!lab.show.slider().pressed());
        assert_eq!(lab.show.slider().preview(), 0.5);
        lab.release();
        assert_eq!(lab.show.slider().value(), 0.5);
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
                assert_eq!(lab.show.slider().preview(), 0.5);
                lab.move_to(center + Vec2::X * 500.);
                assert_eq!(lab.show.slider().preview(), 1.);
                lab.move_to(center - Vec2::X * 500.);
                lab.release();
                assert_eq!(lab.show.slider().value(), 0.);
                assert!(lab.drag.is_none());
            }
        }
    }
}

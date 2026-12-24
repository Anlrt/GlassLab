use super::{fluid::Fluid, pad::Action, quick::Quick};
use glass_lab::{
    Profile, Reveal,
    optics::{Animated, Glass, Rect, Shape, Spring, Vec2},
    view::{OpticalModel, Size},
};
use std::io;

pub const SCENES: usize = 5;
pub const TRAVEL: f32 = 120.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Tab(usize),
    Wallpaper,
    Fullscreen,
    Auto,
    Reset,
    Save,
    Slider(usize),
    Mode(bool),
    Optics,
    Lens,
    Menu,
    Switch,
    Paper(u32),
    Hide,
    Help,
    Tile(usize),
    Level(usize),
    Mixer,
}
#[derive(Clone, Copy)]
pub struct Layout {
    pub size: Size,
    pub scale: f32,
    pub w: f32,
    pub h: f32,
    pub panel: Rect,
    pub center: Vec2,
}
impl Layout {
    pub fn new(size: Size) -> Self {
        let scale = (size.1 as f32 / 860.).min(size.0 as f32 / 1200.);
        let w = size.0 as f32 / scale;
        let h = size.1 as f32 / scale;
        Self {
            size,
            scale,
            w,
            h,
            panel: Rect::new(w - 390., h / 2. - 275., 342., 572.),
            center: Vec2::new((w - 350.) / 2., h * 0.49),
        }
    }
    fn slider(&self, p: Vec2) -> f32 {
        ((p.x - self.panel.x - 28.) / (self.panel.width - 56.)).clamp(0., 1.)
    }
    pub fn track(&self) -> Rect {
        Rect::centered(self.center, Vec2::new(414., 148.))
    }
    fn clamp(&self, p: Vec2, hidden: bool) -> Vec2 {
        let right = if hidden {
            self.w - 70.
        } else {
            self.panel.x - 70.
        };
        p.clamp(Vec2::new(72., 122.), Vec2::new(right, self.h - 106.))
    }
}
pub struct Lab {
    pub layout: Layout,
    pub reference_layout: bool,
    pub refresh_millihertz: u32,
    pub quick: Quick,
    pub active: usize,
    pub backdrop: u32,
    pub photo: bool,
    pub profile: Profile,
    pub optical_model: OpticalModel,
    pub merge: Animated,
    pub morph: Animated,
    pub switch_mix: Animated,
    pub switch: Animated,
    switch_was_on: bool,
    switch_dragged: bool,
    menu_grab: Option<Vec2>,
    pub held: Animated,
    pub layered: bool,
    pub grip: [Animated; 5],
    pub presets: [Profile; 2],
    pub auto: bool,
    pub frozen: bool,
    pub timer: f32,
    pub hidden: bool,
    pub help: bool,
    pub menu: Reveal,
    pub selected_paper: Option<u32>,
    pub mode: Animated,
    pub tab: Animated,
    pub lens: [Animated; 2],
    pub fluid: Fluid,
    pub light: Animated,
    pub targets: Vec<(Rect, Hit)>,
    pub drag: Option<(Hit, Vec2)>,
    pub focus: Option<usize>,
    pub cursor: Vec2,
    pub toast: String,
    pub message_time: f32,
    pub fps: u32,
    pub fullscreen: bool,
    pub pad: bool,
}
impl Lab {
    pub fn new(size: Size) -> Self {
        let layout = Layout::new(size);
        let at = |v| Animated::new(v, Spring::SNAPPY);
        Self {
            layout,
            reference_layout: false,
            refresh_millihertz: 0,
            quick: Quick::default(),
            active: 0,
            backdrop: 0,
            photo: false,
            profile: Profile::default(),
            optical_model: OpticalModel::Enhanced,
            merge: at(0.),
            morph: at(0.),
            switch_mix: at(0.),
            switch: at(1.),
            switch_was_on: true,
            switch_dragged: false,
            menu_grab: None,
            held: at(0.),
            layered: true,
            grip: [at(0.); 5],
            presets: [Profile::default(), Profile::matte()],
            auto: false,
            frozen: false,
            timer: 0.,
            hidden: false,
            help: false,
            menu: Reveal::default(),
            selected_paper: None,
            mode: at(0.),
            tab: at(0.),
            lens: [at(layout.center.x), at(layout.center.y)],
            fluid: Fluid::default(),
            light: at(-34.),
            targets: vec![],
            drag: None,
            focus: None,
            cursor: Vec2::ZERO,
            toast: String::new(),
            message_time: 0.,
            fps: 0,
            fullscreen: false,
            pad: false,
        }
    }
    pub fn resize(&mut self, size: Size) {
        self.cancel_drag();
        self.layout = Layout::new(size);
        self.center();
        self.targets.clear();
    }
    pub fn center(&mut self) {
        let at = self.layout.center;
        self.lens[0].snap(at.x);
        self.lens[1].snap(at.y);
        self.fluid = Fluid::default();
    }
    pub fn message(&mut self, msg: impl Into<String>) {
        self.toast = msg.into();
        self.message_time = 2.5;
    }
    pub fn save(&mut self) {
        let save = || -> io::Result<std::path::PathBuf> {
            let root = std::env::var_os("LOCALAPPDATA")
                .map(std::path::PathBuf::from)
                .unwrap_or(std::env::current_dir()?)
                .join("GlassLab");
            std::fs::create_dir_all(&root)?;
            let path = root.join("material.json");
            let tmp = root.join(format!("material-{}.tmp", std::process::id()));
            std::fs::write(&tmp, self.profile.to_json()?)?;
            std::fs::rename(tmp, &path)?;
            Ok(path)
        };
        match save() {
            Ok(_) => self.message(r"Сохранено в %LOCALAPPDATA%\GlassLab\material.json"),
            Err(_) => self.message("Не удалось сохранить профиль"),
        }
    }
    pub fn set_profile(&mut self, p: Profile) {
        self.frozen = false;
        self.presets[self.profile.frosted as usize] = self.profile;
        self.profile = p;
        self.presets[p.frosted as usize] = p;
        self.mode
            .animate_to(p.frosted as u8 as f32, Spring::new(0.34, 0.18));
    }
    pub fn values(&self) -> [f32; 5] {
        let p = &self.profile;
        [
            p.refraction,
            (p.depth - 1.) / 79.,
            p.frost / 40.,
            p.dispersion,
            p.specular,
        ]
    }
    fn adjust(&mut self, i: usize, v: f32) {
        let v = v.clamp(0., 1.);
        let p = &mut self.profile;
        match i {
            0 => p.refraction = v,
            1 => p.depth = 1. + v * 79.,
            2 => p.frost = v * 40.,
            3 => p.dispersion = v,
            _ => p.specular = v,
        }
    }
    pub fn aim(&mut self, p: Vec2) {
        let pt = self.layout.clamp(p, self.hidden);
        self.lens[0].animate_to(pt.x, Spring::INTERACTIVE);
        self.lens[1].animate_to(pt.y, Spring::INTERACTIVE);
    }
    pub fn move_menu(&mut self, anchor: Vec2) {
        // Keep room for the open panel, including a small rebound. A closed
        // button can therefore be reopened at its anchor without clipping.
        let right = if self.hidden {
            self.layout.w
        } else {
            self.layout.panel.x
        };
        let p = anchor.clamp(
            Vec2::new(215., 263.),
            Vec2::new(right - 215., self.layout.h - 261.),
        );
        let spring = Spring::new(0.235, 0.24);
        self.lens[0].animate_to(p.x, spring);
        self.lens[1].animate_to(p.y, spring);
    }
    pub fn material(&self) -> glass_lab::optics::Material {
        let mut m = self.profile.material();
        let other = self.presets[!self.profile.frosted as usize].material();
        let t = (self.mode.value - self.mode.target).abs().min(1.);
        let mix = |a: f32, b: f32| a + (b - a) * t;
        m.refraction = mix(m.refraction, other.refraction);
        m.depth = mix(m.depth, other.depth);
        m.frost = mix(m.frost, other.frost);
        m.dispersion = mix(m.dispersion, other.dispersion);
        m.specular = mix(m.specular, other.specular);
        m.dim = mix(m.dim, other.dim);
        let opacity = self.mode.value.clamp(0., 1.);
        if opacity > 0. {
            m.tint = Some(glass_lab::optics::Color::hex(0x162f52).with_alpha(0.36 * opacity));
        }
        m
    }
    pub fn position(&self) -> Vec2 {
        Vec2::new(self.lens[0].value, self.lens[1].value)
    }
    pub fn surface(&self, rect: Rect) -> Glass {
        let menu = self.morph.value.clamp(0., 1.);
        let slide = self.switch_mix.value.clamp(0., 1.);
        let radius = rect.width.min(rect.height) * 0.5;
        let corner = radius + (40. - radius) * menu;
        self.fluid
            .surface(Glass::new(rect).shape(Shape::Rounded(corner)), menu, slide)
    }
    pub fn playing(&self) -> bool {
        self.auto && !self.frozen
    }
    pub fn hit(&self, p: Vec2) -> Option<Hit> {
        self.targets
            .iter()
            .rev()
            .find(|(r, h)| {
                if matches!(h, Hit::Lens | Hit::Menu | Hit::Switch) {
                    return self.surface(*r).contains(p)
                        || (*h == Hit::Switch && Glass::new(self.layout.track()).contains(p));
                }
                p.x >= r.x && p.x <= r.x + r.width && p.y >= r.y && p.y <= r.y + r.height
            })
            .map(|(_, h)| *h)
    }
    pub fn activate(&mut self, h: Hit) {
        // Compare the same frame, including focus and any menu selection.
        if h == Hit::Optics {
            self.optical_model = match self.optical_model {
                OpticalModel::Enhanced => OpticalModel::Classic,
                OpticalModel::Classic => OpticalModel::Enhanced,
            };
            return;
        }
        if matches!(
            h,
            Hit::Tab(_) | Hit::Reset | Hit::Menu | Hit::Paper(_) | Hit::Switch
        ) {
            self.frozen = false;
        }
        self.selected_paper = None;
        match h {
            Hit::Tab(i) => {
                if self.active != i {
                    self.aim(self.layout.center);
                    self.timer = 0.;
                    self.focus = None;
                    self.cancel_drag();
                    self.targets.clear();
                }
                self.active = i;
                self.merge
                    .animate_to(if i == 1 { 1. } else { 0. }, Spring::new(0.52, 0.22));
                self.tab.animate_to(i as f32, Spring::new(0.35, 0.16));
                self.morph
                    .animate_to(if i == 2 { 1. } else { 0. }, Spring::new(0.49, 0.12));
                self.switch_mix
                    .animate_to(if i == 3 { 1. } else { 0. }, Spring::new(0.46, 0.12));
                self.menu.set(i == 2);
            }
            Hit::Wallpaper => self.backdrop = (self.backdrop + 1) % if self.photo { 4 } else { 3 },
            Hit::Paper(id) => {
                self.backdrop = id;
                self.menu.set(false);
                self.auto = false;
            }
            Hit::Fullscreen => self.fullscreen = !self.fullscreen,
            Hit::Auto if self.frozen => self.frozen = false,
            Hit::Auto if self.auto => self.frozen = true,
            Hit::Auto => {
                self.auto = true;
                self.timer = 0.;
            }
            Hit::Reset => {
                self.cancel_drag();
                if self.active == 4 {
                    self.quick = Quick::default();
                }
                self.set_switch(true);
                self.set_profile(Profile::default());
                self.presets = [Profile::default(), Profile::matte()];
                self.aim(self.layout.center);
                self.auto = false;
            }
            Hit::Save => self.save(),
            Hit::Mode(on) => {
                if on != self.profile.frosted {
                    self.set_profile(self.presets[on as usize]);
                }
            }
            Hit::Menu => {
                self.menu.set(!self.menu.open());
                self.auto = false;
            }
            Hit::Switch => {
                self.auto = false;
                self.set_switch(self.switch.target < 0.5);
            }
            Hit::Tile(_) | Hit::Mixer | Hit::Level(_) => {
                self.auto = false;
                self.frozen = false;
                self.focus = None;
                self.quick.activate(h);
            }
            Hit::Hide => {
                if self.active == 4 {
                    self.cancel_drag();
                    self.targets.clear();
                }
                self.hidden = !self.hidden;
                self.help = false;
                self.focus = None;
                if !self.hidden && !self.frozen {
                    if self.active == 2 {
                        self.move_menu(self.position());
                    } else {
                        self.aim(self.position());
                    }
                }
            }
            Hit::Help => self.help = !self.help,
            _ => {}
        }
    }
    fn set_switch(&mut self, on: bool) {
        self.switch
            .animate_to(on as u8 as f32, Spring::new(0.43, 0.33));
    }
    pub fn cancel_drag(&mut self) {
        self.menu_grab = None;
        if matches!(self.drag.take(), Some((Hit::Switch, _))) {
            self.set_switch(self.switch_was_on);
        }
    }
    pub fn release(&mut self) {
        let drag = self.drag.take();
        if matches!(drag, Some((Hit::Menu, _))) && self.menu_grab.take().is_some() {
            self.activate(Hit::Menu);
        }
        if let Some((Hit::Switch, _)) = drag {
            if !self.switch_dragged {
                self.set_switch(!self.switch_was_on);
            } else {
                self.set_switch(self.cursor.x >= self.layout.center.x);
            }
        }
    }
    pub fn press(&mut self) {
        if self.help {
            self.help = false;
            return;
        }
        let p = self.cursor;
        let h = self.hit(p);
        if h != Some(Hit::Optics) {
            self.focus = None;
        }
        match h {
            Some(hit @ Hit::Level(i)) => {
                self.activate(hit);
                let rail = self.quick.rail(i, self.layout, self.hidden);
                self.drag = Some((hit, Vec2::new(rail.x, rail.width)));
                self.quick.adjust(i, (p.x - rail.x) / rail.width);
            }
            Some(Hit::Switch) => {
                self.frozen = false;
                self.auto = false;
                self.switch_was_on = self.switch.target >= 0.5;
                self.switch_dragged = false;
                self.drag = Some((Hit::Switch, p));
            }
            Some(Hit::Lens) => {
                self.frozen = false;
                self.auto = false;
                self.drag = Some((Hit::Lens, p - self.position()));
            }
            Some(Hit::Menu) => {
                self.frozen = false;
                self.auto = false;
                self.menu_grab = Some(p);
                self.drag = Some((Hit::Menu, p - self.position()));
            }
            Some(Hit::Slider(i)) => {
                self.drag = Some((Hit::Slider(i), Vec2::ZERO));
                self.adjust(i, self.layout.slider(p));
            }
            Some(other) => self.activate(other),
            None if self.active == 2 => {
                self.frozen = false;
                self.menu.set(false);
                self.auto = false;
            }
            None if self.active < 2 && (self.hidden || p.x < self.layout.panel.x - 12.) => {
                self.frozen = false;
                self.auto = false;
                self.aim(p);
                self.drag = Some((Hit::Lens, Vec2::ZERO));
            }
            _ => {}
        }
    }
    pub fn move_to(&mut self, p: Vec2) {
        self.cursor = p;
        if let Some((hit, offset)) = self.drag {
            match hit {
                Hit::Level(i) => self.quick.adjust(i, (p.x - offset.x) / offset.y),
                Hit::Slider(i) => self.adjust(i, self.layout.slider(p)),
                Hit::Lens => self.aim(p - offset),
                Hit::Menu if self.menu_grab.is_none_or(|start| p.distance(start) >= 5.) => {
                    self.menu_grab = None;
                    self.move_menu(p - offset);
                }
                Hit::Switch if self.switch_dragged || (p.x - offset.x).abs() >= 5. => {
                    self.switch_dragged = true;
                    let t = 0.5 + (p.x - self.layout.center.x) / (TRAVEL * 2.);
                    self.switch.animate_to(t.clamp(0., 1.), Spring::INTERACTIVE);
                }
                _ => {}
            }
        }
        if self.frozen {
            return;
        }
        let v = (p / Vec2::new(self.layout.w, self.layout.h) - Vec2::splat(0.5))
            .clamp(Vec2::splat(-0.5), Vec2::splat(0.5));
        self.light
            .animate_to(-34. + v.x * 32. + v.y * 12., Spring::new(0.48, 0.));
    }
    pub fn command(&mut self, a: Action) {
        use Action::*;
        if self.help {
            if matches!(a, Back | Confirm) {
                self.help = false;
            }
            return;
        }
        if self.active == 4 && self.quick_command(a) {
            return;
        }
        if self.active == 2 && self.menu.open() && !self.auto && self.focus.is_none() {
            match a {
                Up | Down => {
                    let prev = self.selected_paper.unwrap_or(self.backdrop.min(2));
                    self.selected_paper = Some((prev + if a == Up { 2 } else { 1 }) % 3);
                    return;
                }
                Confirm if self.selected_paper.is_some() => {
                    self.activate(Hit::Paper(self.selected_paper.unwrap()));
                    return;
                }
                _ => {}
            }
        }
        match a {
            Freeze => self.frozen = !self.frozen,
            ToggleOptics => self.activate(Hit::Optics),
            Step => {
                self.frozen = true;
                self.advance(1. / 60.);
            }
            Move(..) if self.frozen => {}
            ToggleLayers => {
                self.layered = !self.layered;
                self.message(if self.layered {
                    "Стеклянные элементы управления"
                } else {
                    "Упрощённые элементы управления"
                });
            }
            Prev => self.activate(Hit::Tab((self.active + SCENES - 1) % SCENES)),
            Next => self.activate(Hit::Tab((self.active + 1) % SCENES)),
            Toggle => self.activate(Hit::Auto),
            Reset => self.activate(Hit::Reset),
            Back => {
                if self.hidden {
                    self.activate(Hit::Hide)
                } else if self.focus.take().is_none() {
                    if self.active == 2 && self.menu.open() {
                        self.activate(Hit::Menu)
                    } else {
                        self.frozen = false;
                        self.auto = false;
                        self.aim(self.layout.center);
                    }
                }
            }
            Up | Down if !self.hidden => {
                self.focus = Some(match self.focus {
                    None => 0,
                    Some(i) if a == Up => (i + 6) % 7,
                    Some(i) => (i + 1) % 7,
                });
            }
            Left | Right => {
                let v = if a == Left { -1. } else { 1. };
                match self.focus {
                    Some(0) => self.activate(Hit::Mode(v > 0.)),
                    Some(i @ 1..=5) => self.adjust(i - 1, self.values()[i - 1] + v * 0.025),
                    _ => self.command(if a == Left { Prev } else { Next }),
                }
            }
            Confirm => match self.focus {
                Some(0) => self.activate(Hit::Mode(!self.profile.frosted)),
                Some(6) => self.save(),
                Some(_) => self.focus = None,
                None if self.active == 2 => self.activate(Hit::Menu),
                None if self.active == 3 => self.activate(Hit::Switch),
                None => self.activate(Hit::Wallpaper),
            },
            Move(x, _) if self.active == 3 && x.abs() > 0.4 => {
                self.auto = false;
                self.set_switch(x > 0.);
            }
            Move(x, y) if self.active == 2 => {
                self.auto = false;
                self.move_menu(
                    Vec2::new(self.lens[0].target, self.lens[1].target) + Vec2::new(x, y) * 8.,
                );
            }
            Move(x, y) if self.active < 2 => {
                self.auto = false;
                self.aim(
                    Vec2::new(self.lens[0].target, self.lens[1].target) + Vec2::new(x, y) * 8.,
                );
            }
            _ => {}
        }
    }
    pub fn update(&mut self, dt: f32) -> bool {
        !self.frozen && self.advance(dt)
    }
    fn advance(&mut self, dt: f32) -> bool {
        if self.auto {
            self.timer += dt;
            let t = self.timer;
            if self.active == 4 {
                self.quick.demo(t);
            } else if self.active == 3 {
                self.set_switch(t % 2.4 < 1.2);
            } else if self.active == 2 {
                let show = t % 3.6 < 2.1;
                if self.menu.open() != show {
                    self.menu.set(show);
                }
                let phase = ((t % 3.6 - 0.40) / 1.46).clamp(0., 1.) * std::f32::consts::TAU;
                self.move_menu(
                    self.layout.center + Vec2::new(phase.sin() * 94., (1. - phase.cos()) * -30.),
                );
            } else {
                let center = self.layout.center;
                let travel = if self.active == 1 {
                    165.
                } else {
                    center.x * 0.46
                };
                self.aim(center + Vec2::new((t * 1.6).sin() * travel, (t * 2.35).sin() * 93.));
            }
            self.light
                .animate_to(-34. + (t * 1.34).sin() * 17., Spring::INTERACTIVE);
        }

        let held = matches!(self.drag, Some((Hit::Lens | Hit::Switch, _)));
        self.held
            .animate_to(held as u8 as f32, Spring::new(0.23, 0.24));
        let mut moving = self.auto
            | (self.active == 4 && self.quick.advance(dt))
            | self.fluid.advance(
                dt,
                &mut self.lens,
                &mut self.merge,
                &mut self.switch,
                self.layout.center,
            )
            | self.morph.step(dt)
            | self.switch_mix.step(dt)
            | self.held.step(dt)
            | self.menu.advance(dt)
            | self.tab.step(dt)
            | self.mode.step(dt)
            | self.light.step(dt);
        for (i, pulse) in self.grip.iter_mut().enumerate() {
            let pressed = matches!(self.drag, Some((Hit::Slider(n), _)) if i == n)
                || self.focus == Some(i + 1);
            pulse.animate_to(pressed as u8 as f32, Spring::new(0.24, 0.38));
            moving |= pulse.step(dt);
        }
        moving
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_optics_on_a_frozen_frame() {
        use crate::View;
        use winit::keyboard::KeyCode;

        let mut lab = Lab::new((720, 450));
        lab.activate(Hit::Tab(4));
        lab.activate(Hit::Mixer);
        lab.set_profile(Profile::matte());
        lab.adjust(1, 0.63);
        lab.update(0.1);
        lab.command(Action::Freeze);
        lab.focus = Some(2);
        let profile = lab.profile;
        assert_eq!(lab.optical_model, OpticalModel::Enhanced);
        assert!(View::keyboard(&mut lab, KeyCode::KeyV, false));
        assert!(!View::keyboard(&mut lab, KeyCode::KeyV, true));
        assert_eq!(lab.optical_model, OpticalModel::Classic);
        lab.draw("DX12");
        let button = lab.targets.iter().find(|t| t.1 == Hit::Optics).unwrap().0;
        lab.move_to(button.center());
        lab.press();
        lab.release();
        assert_eq!(lab.optical_model, OpticalModel::Enhanced);
        assert_eq!(lab.profile, profile);
        assert_eq!(lab.focus, Some(2));
        assert_eq!(lab.active, 4);
        assert!(lab.quick.open() && lab.frozen);

        lab.activate(Hit::Hide);
        lab.command(Action::ToggleOptics);
        lab.draw("DX12");
        assert_eq!(lab.optical_model, OpticalModel::Classic);
        assert!(lab.hidden && lab.frozen);
        assert!(!lab.targets.iter().any(|t| t.1 == Hit::Optics));
        lab.activate(Hit::Hide);
        lab.reference_layout = true;
        for i in 0..SCENES {
            lab.activate(Hit::Tab(i));
            lab.draw("DX12");
            assert!(!lab.targets.iter().any(|t| t.1 == Hit::Optics));
        }
    }

    #[test]
    fn menu_drag_has_weight_and_does_not_toggle_on_release() {
        let mut lab = Lab::new((1600, 900));
        lab.activate(Hit::Tab(2));
        for _ in 0..180 {
            lab.update(1. / 60.);
        }
        lab.draw("DX12");
        let anchor = lab.layout.center;
        let header = anchor - Vec2::new(34., 100.);
        lab.move_to(header);
        lab.press();
        lab.move_to(header + Vec2::new(100., 85.));
        lab.update(1. / 60.);
        lab.release();
        let delta = lab.position() - anchor;
        assert!(delta.x > 0. && delta.x < 60.);
        assert!(lab.menu.open());
        for _ in 0..180 {
            lab.update(1. / 60.);
        }
        lab.draw("DX12");
        assert!((lab.position() - anchor - Vec2::new(100., 85.)).length() < 0.001);
        lab.press();
        lab.release();
        assert!(!lab.menu.open());
        lab.command(Action::Move(-0.9, 0.));
        lab.update(0.1);
        assert!(lab.position().x < anchor.x + 100.);
    }
    #[test]
    fn diagonal_stretch_tracks_the_visible_lens_and_rebounds() {
        let mut lab = Lab::new((1600, 900));
        lab.aim(lab.layout.center + Vec2::splat(160.));
        for _ in 0..6 {
            lab.update(1. / 60.);
        }
        let rect = Rect::centered(lab.position(), Vec2::splat(302.));
        let strain = lab.surface(rect).strain();
        assert!(strain.x.abs() < 0.001 && (0.055..0.12).contains(&strain.y));
        lab.draw("DX12");
        let axis = Vec2::ONE.normalize();
        assert_eq!(lab.hit(lab.position() + axis * 154.), Some(Hit::Lens));
        assert_ne!(lab.hit(lab.position() + axis * 165.), Some(Hit::Lens));
        assert_eq!(lab.hit(lab.position() - axis * 165.), Some(Hit::Lens));
        assert_ne!(
            lab.hit(lab.position() + axis.perp() * 148.),
            Some(Hit::Lens)
        );
        lab.command(Action::Freeze);
        assert!(!lab.update(1.));
        assert_eq!(lab.surface(rect).strain(), strain);
        for _ in 0..4 {
            lab.command(Action::Step);
        }
        assert!(lab.surface(rect).strain().y < -0.01);
        for _ in 0..5 {
            lab.command(Action::Step);
        }
        assert!((0.003..0.01).contains(&lab.surface(rect).strain().y));
        lab.command(Action::Freeze);
        for _ in 0..90 {
            lab.update(1. / 60.);
        }
        assert_eq!(lab.surface(rect).strain(), Vec2::ZERO);
        assert!(!lab.update(1. / 60.));
    }

    #[test]
    fn joining_transfers_momentum_across_refresh_rates() {
        let sweep = |hz: usize| {
            let mut lab = Lab::new((1600, 900));
            let dt = 1. / hz as f32;
            lab.activate(Hit::Tab(1));
            for _ in 0..hz * 2 {
                lab.update(dt);
            }
            assert!(!lab.update(dt));
            let origin = lab.fluid.satellites(1., Vec2::ZERO)[0].rect.center();
            lab.aim(lab.layout.center + Vec2::new(-125., 32.));
            for _ in 0..hz / 10 {
                lab.update(dt);
            }
            let side = lab.fluid.satellites(1., Vec2::ZERO)[0];
            let at = side.rect.center();
            let strain = side.strain();
            assert!(at.x < origin.x - 4. && lab.fluid.offset().x > 1.);
            assert!(strain.length() > 0.01);
            lab.aim(lab.layout.center + Vec2::new(0., -260.));
            for _ in 0..hz * 2 {
                lab.update(dt);
            }
            assert!(!lab.update(dt));
            assert_eq!(lab.fluid.offset(), Vec2::ZERO);
            (at, strain)
        };
        let (at, strain) = sweep(60);
        for hz in [120, 240] {
            let (p, s) = sweep(hz);
            assert!(at.distance(p) < 0.01 && strain.distance(s) < 0.001);
        }
    }

    #[test]
    fn inspect_one_frame_without_losing_motion() {
        let mut lab = Lab::new((1600, 900));
        lab.activate(Hit::Auto);
        lab.update(0.1);
        let position = lab.position();
        let speed = lab.lens[0].velocity;
        let light = lab.light.target;
        lab.activate(Hit::Auto);
        lab.move_to(Vec2::ZERO);
        lab.command(Action::Move(1., 0.));
        assert!(!lab.update(1.));
        assert_eq!(position, lab.position());
        assert_eq!(speed, lab.lens[0].velocity);
        assert_eq!(light, lab.light.target);
        lab.command(Action::Step);
        assert_ne!(position, lab.position());
        assert_eq!(lab.timer, 0.1 + 1. / 60.);
        assert!(!lab.update(1.));
        lab.activate(Hit::Auto);
        assert!(lab.playing());
        lab.update(0.1);
        assert!(lab.timer > 0.2);
        lab.activate(Hit::Tab(2));
        lab.command(Action::Freeze);
        lab.command(Action::Step);
        let k = lab.menu.progress();
        assert!(k > 0. && k < 1.);
        assert!(!lab.update(0.2));
        assert_eq!(k, lab.menu.progress());
        lab.activate(Hit::Reset);
        assert!(!lab.auto && !lab.frozen);
    }
    #[test]
    fn switch_input_and_cancel() {
        let mut lab = Lab::new((1600, 900));
        lab.command(Action::Prev);
        lab.command(Action::Prev);
        assert_eq!(lab.active, 3);
        for _ in 0..120 {
            lab.update(1. / 60.);
        }
        lab.draw("DX12");
        let center = lab.layout.center;
        lab.move_to(center);
        lab.press();
        lab.release();
        assert_eq!(lab.switch.target, 0.);
        lab.press();
        lab.move_to(center + Vec2::new(95., 0.));
        assert!(lab.switch.target > 0.5 && lab.switch.target < 1.);
        lab.cancel_drag();
        assert_eq!(lab.switch.target, 0.);
        lab.move_to(center);
        lab.press();
        lab.move_to(center + Vec2::new(80., 0.));
        lab.release();
        assert_eq!(lab.switch.target, 1.);
        lab.command(Action::Confirm);
        assert_eq!(lab.switch.target, 0.);
        lab.command(Action::Move(0.9, 0.));
        assert_eq!(lab.switch.target, 1.);
    }
    #[test]
    fn menu_reversal_keeps_the_same_surface() {
        let mut lab = Lab::new((1280, 720));
        let rect = |app: &mut Lab| app.draw("DX12").scene.layers()[0].parts[0].rect;
        let start = rect(&mut lab);
        lab.activate(Hit::Tab(2));
        assert_eq!(rect(&mut lab), start);
        lab.update(0.09);
        let during = rect(&mut lab);
        assert_ne!(during, start);
        lab.activate(Hit::Tab(0));
        assert_eq!(rect(&mut lab), during);
        for _ in 0..180 {
            lab.update(1. / 120.);
        }
        assert_eq!(rect(&mut lab), start);
    }
    #[test]
    fn lightweight_mode_does_not_change_material_or_scene() {
        let mut lab = Lab::new((1920, 1080));
        let initial = lab.profile;
        assert_eq!(lab.draw("DX12").accents.layers().len(), 7);
        lab.command(Action::ToggleLayers);
        assert!(lab.draw("DX12").accents.is_empty());
        assert_eq!(lab.profile, initial);
        lab.command(Action::ToggleLayers);
        lab.activate(Hit::Hide);
        assert!(lab.draw("DX12").accents.is_empty());
    }
    #[test]
    fn ranges() {
        let mut l = Lab::new((1280, 720));
        for v in [-1., 0.5, 2.] {
            for i in 0..5 {
                l.adjust(i, v);
            }
            assert!(l.profile.to_json().is_ok())
        }
    }
    #[test]
    fn drag_and_material_memory() {
        let mut lab = Lab::new((1280, 720));
        lab.draw("DX12");
        let row = lab
            .targets
            .iter()
            .find(|(_, h)| *h == Hit::Slider(0))
            .unwrap()
            .0;
        lab.move_to(row.center());
        lab.press();
        lab.drag = None;
        assert!((lab.profile.refraction - 0.5).abs() < 0.001);
        lab.activate(Hit::Mode(true));
        lab.activate(Hit::Mode(false));
        assert!((lab.profile.refraction - 0.5).abs() < 0.001);
        lab.move_to(lab.layout.center);
        lab.press();
        let delta = Vec2::new(50., -24.);
        lab.move_to(lab.layout.center + delta);
        for _ in 0..60 {
            lab.update(1. / 60.);
        }
        assert!((lab.position() - lab.layout.center - delta).length() < 0.01);
    }
    #[test]
    fn controller_paper() {
        let mut lab = Lab::new((1920, 1080));
        lab.command(Action::Prev);
        lab.command(Action::Prev);
        lab.command(Action::Prev);
        lab.command(Action::Down);
        lab.command(Action::Confirm);
        assert_eq!(lab.backdrop, 1);
        assert!(!lab.menu.open());
    }
    #[test]
    fn tab_and_menu() {
        let mut l = Lab::new((1920, 1080));
        l.command(Action::Prev);
        l.command(Action::Prev);
        l.command(Action::Prev);
        assert!(l.menu.open());
        l.command(Action::Back);
        assert!(!l.menu.open());
        l.command(Action::Next);
        assert_eq!(l.active, 3);
        l.command(Action::Next);
        assert_eq!(l.active, 4);
        l.command(Action::Next);
        assert_eq!(l.active, 0);
        for _ in 0..100 {
            l.update(1. / 60.);
        }
        assert!(!l.update(1. / 60.));
    }
}

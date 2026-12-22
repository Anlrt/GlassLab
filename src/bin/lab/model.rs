use super::pad::Action;
use glass_lab::{
    Profile, Reveal,
    optics::{Animated, Rect, Spring, Vec2},
    view::Size,
};
use std::io;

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
    Lens,
    Menu,
    Paper(u32),
    Hide,
    Help,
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
    pub active: usize,
    pub backdrop: u32,
    pub photo: bool,
    pub profile: Profile,
    pub merge: Animated,
    pub presets: [Profile; 2],
    pub auto: bool,
    pub timer: f32,
    pub hidden: bool,
    pub help: bool,
    pub menu: Reveal,
    pub selected_paper: Option<u32>,
    pub mode: Animated,
    pub tab: Animated,
    pub lens: [Animated; 2],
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
            active: 0,
            backdrop: 0,
            photo: false,
            profile: Profile::default(),
            merge: at(0.),
            presets: [Profile::default(), Profile::matte()],
            auto: false,
            timer: 0.,
            hidden: false,
            help: false,
            menu: Reveal::default(),
            selected_paper: None,
            mode: at(0.),
            tab: at(0.),
            lens: [at(layout.center.x), at(layout.center.y)],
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
        self.layout = Layout::new(size);
        self.center();
        self.targets.clear();
        self.drag = None;
    }
    pub fn center(&mut self) {
        let at = self.layout.center;
        self.lens[0].snap(at.x);
        self.lens[1].snap(at.y);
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
    pub fn hit(&self, p: Vec2) -> Option<Hit> {
        self.targets
            .iter()
            .rev()
            .find(|(r, h)| {
                if *h == Hit::Lens {
                    return ((p - r.center()) / Vec2::new(r.width, r.height)).length() <= 0.52;
                }
                p.x >= r.x && p.x <= r.x + r.width && p.y >= r.y && p.y <= r.y + r.height
            })
            .map(|(_, h)| *h)
    }
    pub fn activate(&mut self, h: Hit) {
        self.selected_paper = None;
        match h {
            Hit::Tab(i) => {
                if self.active != i {
                    self.aim(self.layout.center);
                    self.timer = 0.;
                    self.focus = None;
                    self.drag = None;
                }
                self.active = i;
                self.merge
                    .animate_to(if i == 1 { 1. } else { 0. }, Spring::new(0.52, 0.22));
                self.tab.animate_to(i as f32, Spring::new(0.35, 0.16));
                self.menu.set(i == 2);
            }
            Hit::Wallpaper => self.backdrop = (self.backdrop + 1) % if self.photo { 4 } else { 3 },
            Hit::Paper(id) => {
                self.backdrop = id;
                self.menu.set(false);
                self.auto = false;
            }
            Hit::Fullscreen => self.fullscreen = !self.fullscreen,
            Hit::Auto => {
                self.auto = !self.auto;
                self.timer = 0.;
                if !self.auto && self.active != 2 {
                    self.aim(self.layout.center);
                }
            }
            Hit::Reset => {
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
            Hit::Hide => {
                self.hidden = !self.hidden;
                self.help = false;
                self.focus = None;
                if !self.hidden {
                    self.aim(self.position());
                }
            }
            Hit::Help => self.help = !self.help,
            _ => {}
        }
    }
    pub fn press(&mut self) {
        self.focus = None;
        if self.help {
            self.help = false;
            return;
        }
        let p = self.cursor;
        let h = self.hit(p);
        match h {
            Some(Hit::Lens) => {
                self.auto = false;
                self.drag = Some((Hit::Lens, p - self.position()));
            }
            Some(Hit::Slider(i)) => {
                self.drag = Some((Hit::Slider(i), Vec2::ZERO));
                self.adjust(i, self.layout.slider(p));
            }
            Some(other) => self.activate(other),
            None if self.active == 2 => {
                self.menu.set(false);
                self.auto = false;
            }
            None if self.hidden || p.x < self.layout.panel.x - 12. => {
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
                Hit::Slider(i) => self.adjust(i, self.layout.slider(p)),
                Hit::Lens => self.aim(p - offset),
                _ => {}
            }
        }
        let v = (p - self.layout.center) / self.layout.h;
        self.light
            .animate_to(-34. + v.x * 72. + v.y * 18., Spring::SNAPPY);
    }
    pub fn command(&mut self, a: Action) {
        use Action::*;
        if self.help {
            if matches!(a, Back | Confirm) {
                self.help = false;
            }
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
            Prev => self.activate(Hit::Tab((self.active + 2) % 3)),
            Next => self.activate(Hit::Tab((self.active + 1) % 3)),
            Toggle => self.activate(Hit::Auto),
            Reset => self.activate(Hit::Reset),
            Back => {
                if self.hidden {
                    self.activate(Hit::Hide)
                } else if self.focus.take().is_none() {
                    if self.active == 2 && self.menu.open() {
                        self.activate(Hit::Menu)
                    } else {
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
                None => self.activate(Hit::Wallpaper),
            },
            Move(x, y) if self.active != 2 => {
                self.auto = false;
                self.aim(
                    Vec2::new(self.lens[0].target, self.lens[1].target) + Vec2::new(x, y) * 8.,
                );
            }
            _ => {}
        }
    }
    pub fn update(&mut self, dt: f32) -> bool {
        if self.auto {
            self.timer += dt;
            let t = self.timer;
            if self.active == 2 {
                let show = t % 3.6 < 2.1;
                if self.menu.open() != show {
                    self.menu.set(show);
                }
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
                .animate_to(-30. + (t * 1.34).sin() * 62., Spring::INTERACTIVE);
        }

        let mut moving = self.auto
            | self.merge.step(dt)
            | self.menu.advance(dt)
            | self.tab.step(dt)
            | self.mode.step(dt)
            | self.light.step(dt);
        for a in &mut self.lens {
            moving |= a.step(dt);
        }
        moving
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
        lab.command(Action::Down);
        lab.command(Action::Confirm);
        assert_eq!(lab.backdrop, 1);
        assert!(!lab.menu.open());
    }
    #[test]
    fn tab_and_menu() {
        let mut l = Lab::new((1920, 1080));
        l.command(Action::Prev);
        assert!(l.menu.open());
        l.command(Action::Back);
        assert!(!l.menu.open());
        l.command(Action::Next);
        assert_eq!(l.active, 0);
        for _ in 0..100 {
            l.update(1. / 60.);
        }
        assert!(!l.update(1. / 60.));
    }
}

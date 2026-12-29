use super::{fluid::Fluid, menu::MenuMotion, pad::Action, quick::Quick};
use glass_lab::{
    Profile, Reveal, SegmentedMotion,
    controls::{Event, GlassSwitch, Slider, Surface},
    fluid::{Droplet, substeps},
    optics::{Animated, Glass, Rect, Shape, Spring, Vec2},
    view::{OpticalModel, Size},
};
use std::io;

pub const SCENES: usize = 6;
#[cfg(test)]
const TRAVEL: f32 = 120.;
const KNOB: Vec2 = Vec2::new(31.68, 22.44);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Tab(usize),
    Palette(u32),
    Seek,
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
    pub fn track(&self) -> Rect {
        Rect::centered(self.center, Vec2::new(414., 148.))
    }
    pub fn reset_bounds(&self) -> Rect {
        let panel = self.panel;
        Rect::centered(
            Vec2::new(panel.x + 28. + (panel.width - 56.) - 10., panel.y + 41.),
            Vec2::splat(46.),
        )
    }
    pub fn save_bounds(&self) -> Rect {
        let panel = self.panel;
        Rect::new(panel.x + 28., panel.y + 495., panel.width - 56., 50.)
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
    pub extended_nav: bool,
    pub show: super::showcase::State,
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
    pub switch: GlassSwitch,
    pub reset_button: Surface,
    pub save_button: Surface,
    menu_grab: Option<Vec2>,
    pub knobs: [Droplet; 5],
    slider_delta: [f32; 5],
    pub layered: bool,
    pub grip: [Animated; 5],
    pub presets: [Profile; 2],
    pub auto: bool,
    pub frozen: bool,
    pub timer: f64,
    pub hidden: bool,
    pub help: bool,
    pub menu: Reveal,
    pub menu_motion: MenuMotion,
    pub selected_paper: Option<u32>,
    pub mode: SegmentedMotion,
    pub tab: SegmentedMotion,
    pub pad_focus: bool,
    pub key_focus: bool,
    pub lens: [Animated; 2],
    pub fluid: Fluid,
    pub light: Animated,
    pub targets: Vec<(Rect, Hit)>,
    pub drag: Option<(Hit, Vec2)>,
    pub focus: Option<usize>,
    pub cursor: Vec2,
    cursor_present: bool,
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
            extended_nav: false,
            show: Default::default(),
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
            switch: GlassSwitch::new(true),
            reset_button: Surface::flat().circle(),
            save_button: Surface::flat(),
            menu_grab: None,
            knobs: [Droplet::default(); 5],
            slider_delta: [0.; 5],
            layered: true,
            grip: [at(0.); 5],
            presets: [Profile::default(), Profile::matte()],
            auto: false,
            frozen: false,
            timer: 0.,
            hidden: false,
            help: false,
            menu: Reveal::default(),
            menu_motion: MenuMotion::default(),
            selected_paper: None,
            mode: SegmentedMotion::new(0),
            tab: SegmentedMotion::new(0),
            pad_focus: false,
            key_focus: false,
            lens: [at(layout.center.x), at(layout.center.y)],
            fluid: Fluid::default(),
            light: at(-34.),
            targets: vec![],
            drag: None,
            focus: None,
            cursor: Vec2::ZERO,
            cursor_present: false,
            toast: String::new(),
            message_time: 0.,
            fps: 0,
            fullscreen: false,
            pad: false,
        }
    }
    pub fn resize(&mut self, size: Size) {
        self.cancel_drag();
        self.pointer_left();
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
        self.slider_delta = [0.; 5];
        self.frozen = false;
        self.presets[self.profile.frosted as usize] = self.profile;
        self.profile = p;
        self.presets[p.frosted as usize] = p;
        self.mode.select(p.frosted as usize);
    }
    pub fn values(&self) -> [f32; 5] {
        Self::slider_values(self.profile.material())
    }

    pub(super) fn slider_values(p: glass_lab::optics::Material) -> [f32; 5] {
        [
            p.refraction,
            (p.depth - 1.) / 79.,
            p.frost / 40.,
            p.dispersion,
            p.specular,
        ]
    }
    pub(super) fn material_rail(&self, i: usize) -> Rect {
        let panel = self.layout.panel;
        let (first, spacing) = if self.reference_layout {
            (159., 69.)
        } else {
            (202., 59.)
        };
        Rect::new(
            panel.x + 28.,
            panel.y + first + spacing * i as f32 + 22.5,
            panel.width - 56.,
            5.,
        )
    }
    pub(super) fn material_thumb(&self, i: usize, rail: Rect, value: f32) -> Rect {
        let pressure = 1. + (2.8 / 11.) * self.grip[i].value;
        let motion = self.knobs[i].sample();
        let stretch = 1. + motion.strain.x + motion.flow.x.abs() * 0.6;
        Slider::thumb_rect(
            rail,
            KNOB * pressure * Vec2::new(stretch, stretch.recip()),
            value,
        )
    }
    fn adjust(&mut self, i: usize, v: f32) {
        let v = v.clamp(0., 1.);
        if !self.frozen {
            self.slider_delta[i] += (v - self.values()[i]) * (self.material_rail(i).width - KNOB.x);
        }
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
        // Preview the material continuously while dragging. The committed
        // profile, including its edited values, only changes on release.
        let opacity = self.mode.position().clamp(0., 1.);
        let t = (opacity - self.profile.frosted as u8 as f32).abs();
        let mix = |a: f32, b: f32| a + (b - a) * t;
        m.refraction = mix(m.refraction, other.refraction);
        m.depth = mix(m.depth, other.depth);
        m.frost = mix(m.frost, other.frost);
        m.dispersion = mix(m.dispersion, other.dispersion);
        m.specular = mix(m.specular, other.specular);
        m.dim = mix(m.dim, other.dim);
        m.tint = (opacity > 0.)
            .then(|| glass_lab::optics::Color::hex(0x162f52).with_alpha(0.36 * opacity));
        m
    }
    pub fn position(&self) -> Vec2 {
        Vec2::new(self.lens[0].value, self.lens[1].value)
    }
    pub fn surface(&self, rect: Rect) -> Glass {
        let menu = self.morph.value.clamp(0., 1.);
        let slide = self.switch_mix.value.clamp(0., 1.);
        let radius = rect.width.min(rect.height) * 0.5;
        let weight = menu * (1. - slide);
        let pose = self.menu_shape();
        let corner = radius + (pose.radius - radius) * weight;
        self.fluid.surface(
            Glass::new(rect).shape(Shape::Rounded(corner)),
            menu,
            slide,
            pose.flow,
            self.switch.deformation(),
        )
    }
    pub fn playing(&self) -> bool {
        self.auto && !self.frozen
    }
    pub fn hit(&self, p: Vec2) -> Option<Hit> {
        self.targets
            .iter()
            .rev()
            .find(|(r, h)| {
                if matches!(h, Hit::Reset) {
                    return self.reset_button.contains(*r, p);
                }
                if matches!(h, Hit::Save) {
                    return self.save_button.contains(*r, p);
                }
                if matches!(h, Hit::Tile(_)) {
                    return Glass::new(*r).contains(p);
                }
                if matches!(h, Hit::Paper(_)) && (self.active != 2 || !self.menu.open()) {
                    return false;
                }
                if matches!(h, Hit::Level(2..)) && !self.quick.open() {
                    return false;
                }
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
        self.menu_motion.hovered = None;
        match h {
            Hit::Tab(i) => {
                if self.active != i {
                    if self.active == super::showcase::INDEX {
                        self.auto = self.show.previous_auto;
                    }
                    if i == super::showcase::INDEX {
                        self.show.previous_auto = self.auto;
                        self.auto |= self.extended_nav;
                    }
                    self.aim(self.layout.center);
                    self.timer = 0.;
                    self.focus = None;
                    self.cancel_drag();
                    self.targets.clear();
                }
                self.active = i;
                self.merge
                    .animate_to(if i == 1 { 1. } else { 0. }, Spring::new(0.52, 0.22));
                self.tab.select(i);
                self.morph
                    .animate_to(if i == 2 { 1. } else { 0. }, Spring::new(0.49, 0.12));
                self.switch_mix
                    .animate_to(if i == 3 { 1. } else { 0. }, Spring::new(0.46, 0.12));
                self.menu.set(i == 2);
            }
            Hit::Palette(i) => {
                self.frozen = false;
                self.show.select(i);
            }
            Hit::Wallpaper if self.active == super::showcase::INDEX => {
                self.activate(Hit::Palette(self.show.palette + 1));
            }
            Hit::Wallpaper => self.backdrop = (self.backdrop + 1) % if self.photo { 4 } else { 3 },
            Hit::Paper(id) => {
                self.backdrop = id;
                self.menu.set(false);
                self.auto = false;
            }
            Hit::Fullscreen => self.fullscreen = !self.fullscreen,
            Hit::Auto if self.frozen => {
                self.frozen = false;
                if self.active == super::showcase::INDEX && self.auto {
                    self.show.resume_sweep();
                }
            }
            Hit::Auto if self.auto => self.pause(),
            Hit::Auto => {
                if self.active == super::showcase::INDEX {
                    self.show.resume_sweep();
                }
                self.auto = true;
                self.timer = 0.;
            }
            Hit::Reset => {
                self.cancel_drag();
                if self.active == 4 {
                    self.quick.reset();
                }
                if self.active == super::showcase::INDEX {
                    self.show.reset();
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
                self.set_switch(!self.switch.preview());
            }
            Hit::Tile(_) | Hit::Mixer | Hit::Level(_) => {
                self.auto = false;
                self.frozen = false;
                self.focus = None;
                self.quick.activate(h);
            }
            Hit::Hide => {
                self.inspector_event(Event::Cancel);
                if self.active >= 4
                    || matches!(
                        self.drag,
                        Some((Hit::Slider(_) | Hit::Tab(_) | Hit::Mode(_), _))
                    )
                {
                    self.cancel_drag();
                }
                self.targets.clear();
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
            Hit::Help => {
                self.inspector_event(Event::Cancel);
                self.help = !self.help;
            }
            _ => {}
        }
    }
    fn set_switch(&mut self, on: bool) {
        self.switch.set_value(on);
    }
    // Both surfaces have stable hit regions. Only the surface that captured
    // the press can commit on release, even after moving over its neighbor.
    fn inspector_event(&mut self, event: Event) -> Option<Hit> {
        let reset = self
            .reset_button
            .interact(self.layout.reset_bounds(), event);
        let save = self.save_button.interact(self.layout.save_bounds(), event);
        reset.map(|_| Hit::Reset).or(save.map(|_| Hit::Save))
    }
    fn inspector_pressed(&self) -> bool {
        self.reset_button.pressed() || self.save_button.pressed()
    }
    pub fn cancel_drag(&mut self) {
        self.inspector_event(Event::Cancel);
        self.menu_grab = None;
        match self.drag.take() {
            Some((Hit::Switch, _)) => {
                self.switch.interact(self.layout.track(), Event::Cancel);
            }
            Some((Hit::Seek, _)) => self.showcase_cancel(),
            Some((Hit::Level(i), _)) => self.level_interact(i, Event::Cancel),
            Some((Hit::Tab(_), _)) => self.tab.cancel(),
            Some((Hit::Mode(_), _)) => self.mode.cancel(),
            _ => {}
        }
    }
    pub fn release(&mut self) {
        if self.inspector_pressed() {
            if let Some(hit) = self.inspector_event(Event::Release(self.cursor)) {
                self.activate(hit);
            }
            return;
        }
        let drag = self.drag.take();
        match drag {
            Some((Hit::Switch, _)) => {
                self.switch
                    .interact(self.layout.track(), Event::Release(self.cursor));
            }
            Some((Hit::Seek, _)) => self.showcase_release(),
            Some((Hit::Level(i), _)) => self.level_interact(i, Event::Release(self.cursor)),
            Some((Hit::Tab(_), _)) => {
                if let Some(i) = self.tab.release()
                    && i != self.active
                {
                    self.activate(Hit::Tab(i));
                }
            }
            Some((Hit::Mode(_), _)) => {
                if let Some(i) = self.mode.release()
                    && (i != 0) != self.profile.frosted
                {
                    self.activate(Hit::Mode(i != 0));
                }
            }
            _ => {}
        }
        if matches!(drag, Some((Hit::Menu, _))) && self.menu_grab.take().is_some() {
            self.activate(Hit::Menu);
        }
    }
    pub fn press(&mut self) {
        self.pad_focus = false;
        self.key_focus = false;
        if self.inspector_pressed() {
            return;
        }
        if self.help {
            self.help = false;
            return;
        }
        let p = self.cursor;
        if let Some(hit) = self.selector_at(p) {
            self.focus = None;
            self.frozen = false;
            self.drag = Some((hit, p));
            match hit {
                Hit::Tab(_) => self.tab.grab(self.tab_track().index(p.x)),
                Hit::Mode(_) => self.mode.grab(self.mode_track().index(p.x)),
                _ => unreachable!(),
            }
            return;
        }
        let h = self.hit(p);
        if h != Some(Hit::Optics) {
            self.focus = None;
        }
        match h {
            Some(Hit::Reset | Hit::Save) => {
                if self.drag.is_none() {
                    self.inspector_event(Event::Press(p));
                }
            }
            Some(Hit::Seek) => self.showcase_press(),
            Some(Hit::Level(i)) => self.level_interact(i, Event::Press(p)),
            Some(Hit::Switch) => {
                self.frozen = false;
                self.auto = false;
                // The live switch may still be morphing out of another scene.
                let thumb = self
                    .targets
                    .iter()
                    .find(|(_, hit)| *hit == Hit::Switch)
                    .map(|(rect, _)| self.surface(*rect))
                    .unwrap_or_else(|| self.switch.thumb(self.layout.track()));
                self.switch
                    .interact_with_thumb(self.layout.track(), Event::Press(p), thumb);
                self.drag = Some((Hit::Switch, p));
            }
            Some(Hit::Lens) => {
                self.frozen = false;
                self.auto = false;
                let delta = p - self.position();
                self.fluid.grip_lens(delta, self.merge.value);
                self.drag = Some((Hit::Lens, delta));
            }
            Some(Hit::Menu) => {
                self.frozen = false;
                self.auto = false;
                self.menu_grab = Some(p);
                self.drag = Some((Hit::Menu, p - self.position()));
            }
            Some(hit @ Hit::Slider(i)) => {
                let rail = self.material_rail(i);
                let v = Self::slider_values(self.material())[i];
                let (drag, value) = Slider::grab(rail, self.material_thumb(i, rail, v), v, p);
                self.drag = Some((hit, drag));
                self.adjust(i, value);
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
                self.fluid.grip_lens(Vec2::ZERO, self.merge.value);
                self.drag = Some((Hit::Lens, Vec2::ZERO));
            }
            _ => {}
        }
    }
    // Keep pointer coordinates and the OS cursor up to date even on a paused
    // frame. Outside a drag, lighting and hover can change pixels.
    pub fn pointer_moved(&mut self, p: Vec2) -> bool {
        let hide_focus = (self.pad_focus || self.key_focus) && !self.frozen && p != self.cursor;
        if hide_focus {
            self.pad_focus = false;
            self.key_focus = false;
        }
        let state = |lab: &Self| {
            (
                lab.light.target,
                lab.menu_motion.hovered,
                lab.selected_paper,
                lab.reset_button.hovered(),
                lab.save_button.hovered(),
            )
        };
        let before = state(self);
        self.move_to(p);
        hide_focus || self.drag.is_some() || before != state(self)
    }

    pub fn pointer_left(&mut self) -> bool {
        self.cursor_present = false;
        let changed =
            self.inspector_pressed() || self.reset_button.hovered() || self.save_button.hovered();
        self.inspector_event(Event::Cancel);
        self.menu_motion.hovered.take().is_some() || changed
    }

    fn refresh_menu_hover(&mut self) {
        if self.frozen {
            return;
        }
        self.menu_motion.hovered = if self.cursor_present
            && self.active == 2
            && self.menu.open()
            && self.selected_paper.is_none()
            && self.drag.is_none()
            && !self.auto
            && !self.help
            && let Some(Hit::Paper(i)) = self.hit(self.cursor)
        {
            Some(i)
        } else {
            None
        };
    }

    pub fn move_to(&mut self, p: Vec2) {
        if !self.frozen && (!self.cursor_present || p != self.cursor) {
            self.selected_paper = None;
        }
        self.cursor_present = true;
        self.cursor = p;
        self.refresh_menu_hover();
        if !self.hidden
            && !self.help
            && self.drag.is_none()
            && self.active != super::showcase::INDEX
        {
            self.inspector_event(Event::Move(p));
        }
        if let Some((hit, offset)) = self.drag {
            match hit {
                Hit::Tab(_) => {
                    let track = self.tab_track();
                    self.tab.drag_to(track.index(p.x), track.count);
                }
                Hit::Mode(_) => self.mode.drag_to(self.mode_track().index(p.x), 2),
                Hit::Seek => self.showcase_move(p),
                Hit::Level(i) => self.level_interact(i, Event::Move(p)),
                Hit::Slider(i) => self.adjust(i, (p.x - offset.x) / offset.y),
                Hit::Lens => self.aim(p - offset),
                Hit::Menu if self.menu_grab.is_none_or(|start| p.distance(start) >= 5.) => {
                    self.menu_grab = None;
                    self.move_menu(p - offset);
                }
                Hit::Switch => {
                    self.switch.interact(self.layout.track(), Event::Move(p));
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
    // A held stick is sampled continuously. Once a control reaches its stop,
    // the in-flight spring schedules its own frames until it settles.
    pub fn pad_command(&mut self, a: Action) -> bool {
        let show_focus = !self.pad_focus && !self.frozen;
        if !self.frozen {
            self.pad_focus = true;
            self.key_focus = false;
        }
        if !matches!(a, Action::Move(..)) {
            self.command(a);
            return true;
        }
        let targets = |lab: &Self| {
            (
                lab.auto,
                lab.lens[0].target,
                lab.lens[1].target,
                lab.switch.target(),
                lab.quick.stick_target(),
                lab.show.slider.preview(),
            )
        };
        let before = targets(self);
        self.command(a);
        show_focus || before != targets(self)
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
        if self.active == super::showcase::INDEX && self.showcase_command(a) {
            return;
        }
        if self.active == 2 && self.menu.open() && !self.auto && self.focus.is_none() {
            match a {
                Up | Down => {
                    let prev = self
                        .menu_motion
                        .hovered
                        .or(self.selected_paper)
                        .unwrap_or(self.backdrop.min(2));
                    self.menu_motion.hovered = None;
                    self.selected_paper = Some((prev + if a == Up { 2 } else { 1 }) % 3);
                    return;
                }
                Confirm if let Some(i) = self.menu_motion.hovered.or(self.selected_paper) => {
                    self.activate(Hit::Paper(i));
                    return;
                }
                _ => {}
            }
        }
        match a {
            Freeze if self.frozen => self.frozen = false,
            Freeze => self.pause(),
            ToggleOptics => self.activate(Hit::Optics),
            Step => {
                self.pause();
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
    fn pause(&mut self) {
        self.slider_delta = [0.; 5];
        self.frozen = true;
    }

    pub fn update(&mut self, dt: f32) -> bool {
        // Pausing an experiment must not strand the Save button mid-press.
        (!self.frozen && self.advance(dt)) | self.reset_button.step(dt) | self.save_button.step(dt)
    }
    fn advance(&mut self, dt: f32) -> bool {
        // The first redraw after sleep supplies a zero delta. Keep the
        // request alive without consuming a pending press or slider motion.
        if !dt.is_finite() || dt <= 0. {
            return true;
        }
        let frame = dt.min(0.4);
        // The menu can open or slide beneath a stationary pointer. Recheck
        // against the last displayed geometry once per frame, not per substep.
        if self.active == 2 {
            self.refresh_menu_hover();
        }
        let speed = std::mem::take(&mut self.slider_delta).map(|d| d / frame.max(0.0001));
        let mut moving = false;
        for (i, h) in substeps(frame).enumerate() {
            // Sample continuous targets at each midpoint, including at 30 Hz.
            let t = self.timer + (i as f64 + 0.5) * f64::from(h);
            moving = self.tick(h, t as f32, &speed);
        }
        if self.auto {
            self.timer += f64::from(frame);
        }
        moving
    }

    fn tick(&mut self, dt: f32, t: f32, speed: &[f32; 5]) -> bool {
        if self.active == super::showcase::INDEX {
            return self
                .show
                .step(dt, self.auto, matches!(self.drag, Some((Hit::Seek, _))))
                | self.light.step(dt)
                | self.tab.step(dt);
        }
        if self.auto {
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

        let pressed = self.drag.map(|(hit, _)| hit);
        let old_velocity = Vec2::new(self.lens[0].velocity, self.lens[1].velocity);
        let mut moving = self.auto
            | (self.active == 4
                && self
                    .quick
                    .advance(dt, self.pad_focus && self.focus.is_none()))
            | self.lens[0].step(dt)
            | self.lens[1].step(dt)
            | self.merge.step(dt)
            | self.switch.step(dt)
            | self.morph.step(dt)
            | self.switch_mix.step(dt)
            | self.menu.advance(dt)
            | self.tab.step(dt)
            | self.mode.step(dt)
            | self.light.step(dt);
        let velocity =
            (old_velocity + Vec2::new(self.lens[0].velocity, self.lens[1].velocity)) * 0.5;
        moving |= self.advance_menu(dt, t, velocity);
        moving |= self.fluid.advance(
            dt,
            self.position() - self.layout.center,
            velocity.clamp_length_max(3200.),
            self.merge.value.max(0.),
            pressed,
        );
        for (i, pulse) in self.grip.iter_mut().enumerate() {
            let down = pressed == Some(Hit::Slider(i));
            let focused = (self.pad_focus && self.focus == Some(i + 1)) || down;
            pulse.animate_to(focused as u8 as f32, Spring::new(0.24, 0.38));
            moving |= pulse.step(dt);
            moving |= self.knobs[i].step(dt, KNOB, Vec2::X * speed[i], down as u8 as f32);
        }
        moving
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspector_buttons_commit_once_on_release_and_cancel_when_hidden() {
        let mut lab = Lab::new((1600, 900));
        lab.draw("test");
        let reset = lab.layout.reset_bounds().center();
        let save = lab.layout.save_bounds().center();
        lab.set_profile(Profile::matte());
        lab.move_to(reset);
        lab.press();
        lab.update(1. / 60.);
        assert!(lab.reset_button.pressure() > 0. && lab.profile.frosted);
        lab.move_to(Vec2::ZERO);
        lab.release();
        assert!(lab.profile.frosted);
        lab.move_to(save);
        lab.press();
        assert!(lab.save_button.pressed());
        lab.activate(Hit::Hide);
        assert!(!lab.save_button.pressed());
        lab.release();
        assert!(lab.toast.is_empty());

        lab.activate(Hit::Hide);
        lab.draw("test");
        lab.move_to(reset);
        lab.press();
        lab.cancel_drag();
        lab.release();
        assert!(lab.profile.frosted);
        lab.press();
        lab.release();
        assert!(!lab.profile.frosted);
        lab.set_profile(Profile::matte());
        lab.release();
        assert!(lab.profile.frosted);
    }

    #[test]
    fn fill_moves_across_the_thumb_and_grabbing_its_edge_preserves_the_value() {
        let mut lab = Lab::new((1920, 1080));
        let rail = lab.material_rail(2);
        for value in [0., 0.25, 0.5, 0.75, 1.] {
            lab.adjust(2, value);
            lab.draw("test");
            let thumb = lab.material_thumb(2, rail, value);
            let grab = thumb.center() + Vec2::X * (thumb.width * 0.36);
            lab.move_to(grab);
            lab.press();
            assert_eq!(lab.values()[2], value);
            for _ in 0..28 {
                lab.update(1. / 120.);
                let r = lab.material_thumb(2, rail, value);
                let fill = rail.x + rail.width * value;
                assert!((r.x + r.width * value - fill).abs() < 0.001);
                assert!(r.x >= rail.x && r.x + r.width <= rail.x + rail.width + 0.001);
            }
            lab.move_to(grab + Vec2::X * (rail.width - thumb.width) * (0.5 - value));
            assert!((lab.values()[2] - 0.5).abs() < 0.00001);
            lab.release();
        }
    }

    #[test]
    fn paused_inspector_does_not_store_a_future_impulse() {
        let mut lab = Lab::new((1600, 900));
        lab.adjust(0, 0.1);
        lab.command(Action::Freeze);
        lab.adjust(0, 0.95);
        lab.command(Action::Freeze);
        lab.update(1. / 60.);
        assert_eq!(lab.knobs[0].sample(), Default::default());
        lab.adjust(0, 0.3);
        lab.update(1. / 60.);
        assert!(lab.knobs[0].sample().flow.x < 0.);
    }

    #[test]
    fn off_center_press_uses_the_rendered_contour_and_settles() {
        let mut lab = Lab::new((1600, 900));
        let center = lab.layout.center;
        lab.draw("DX12");
        lab.move_to(center + Vec2::new(95., 75.));
        lab.press();
        for _ in 0..90 {
            lab.update(1. / 60.);
        }
        assert!(!lab.update(1. / 60.));
        let surface = lab.draw("DX12").scene.layers()[0].parts[0];
        assert!(surface.strain().y > 0.01);
        assert_eq!(surface.shape, Shape::Rounded(surface.rect.width * 0.5));
        for n in 0..32 {
            let dir = Vec2::from_angle(n as f32 * std::f32::consts::TAU / 32.);
            for r in [144., 150., 155., 160., 170.] {
                let p = center + dir * r;
                assert_eq!(surface.contains(p), lab.hit(p) == Some(Hit::Lens));
            }
        }
        lab.cancel_drag();
        for _ in 0..90 {
            lab.update(1. / 60.);
        }
        assert!(!lab.update(1. / 60.));
        assert_eq!(lab.draw("DX12").scene.layers()[0].parts[0].rect.width, 302.);
    }

    #[test]
    fn automatic_motion_agrees_at_matching_times_with_uneven_frames() {
        let run = |intervals: &[f32]| {
            let mut lab = Lab::new((1600, 900));
            lab.activate(Hit::Tab(1));
            lab.activate(Hit::Auto);
            let mut result = Vec::new();
            for _ in 0..8 {
                let mut time = 0.;
                for &dt in intervals.iter().cycle() {
                    let h = dt.min(0.25 - time);
                    lab.update(h);
                    time += h;
                    if time >= 0.25 {
                        break;
                    }
                }
                result.push((
                    lab.position() + lab.fluid.offset(),
                    lab.fluid.satellites(1., Vec2::ZERO)[0].rect.center(),
                ));
            }
            result
        };
        let reference = run(&[1. / 240.]);
        for frames in [
            &[1. / 30.][..],
            &[1. / 144.],
            &[1. / 165.],
            &[0.006, 0.038, 0.012, 0.005, 0.062],
        ] {
            for ((p, s), (q, t)) in run(frames).iter().zip(&reference) {
                assert!(
                    p.distance(*q) < 0.35 && s.distance(*t) < 0.35,
                    "{frames:?}: {p:?}, {s:?} vs {q:?}, {t:?}"
                );
            }
        }
    }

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
        assert_eq!(lab.timer, f64::from(0.1_f32) + f64::from(1_f32 / 60.));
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
    fn switch_follows_the_grabbed_point_and_snaps_from_the_thumb_center() {
        let mut lab = Lab::new((1600, 900));
        lab.activate(Hit::Tab(3));
        for _ in 0..120 {
            lab.update(1. / 60.);
        }
        lab.draw("DX12");
        let center = lab.layout.center;
        lab.move_to(center + Vec2::X * (TRAVEL - 88.));
        lab.press();
        lab.move_to(center + Vec2::X * (TRAVEL - 96.));
        assert!((lab.switch.target() - (1. - 8. / (2. * TRAVEL))).abs() < 0.001);
        lab.move_to(center - Vec2::X * 30.);
        lab.release();
        assert_eq!(lab.switch.target(), 1.);
    }

    #[test]
    fn switch_input_and_cancel() {
        let mut lab = Lab::new((1600, 900));
        for _ in 3..SCENES {
            lab.command(Action::Prev);
        }
        assert_eq!(lab.active, 3);
        for _ in 0..120 {
            lab.update(1. / 60.);
        }
        lab.draw("DX12");
        let center = lab.layout.center;
        lab.move_to(center);
        lab.press();
        lab.release();
        assert_eq!(lab.switch.target(), 0.);
        lab.press();
        lab.move_to(center + Vec2::new(95., 0.));
        assert!(lab.switch.target() > 0.5 && lab.switch.target() < 1.);
        lab.cancel_drag();
        assert_eq!(lab.switch.target(), 0.);
        lab.move_to(center);
        lab.press();
        lab.move_to(center + Vec2::new(80., 0.));
        lab.release();
        assert_eq!(lab.switch.target(), 1.);
        lab.command(Action::Confirm);
        assert_eq!(lab.switch.target(), 0.);
        lab.command(Action::Move(0.9, 0.));
        assert_eq!(lab.switch.target(), 1.);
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
        // Only the two large selectors are optical surfaces. The five
        // material handles are vector ink in either quality setting.
        assert_eq!(lab.draw("DX12").accents.layers().len(), 2);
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
        for _ in 2..SCENES {
            lab.command(Action::Prev);
        }
        lab.command(Action::Down);
        lab.command(Action::Confirm);
        assert_eq!(lab.backdrop, 1);
        assert!(!lab.menu.open());
    }
    #[test]
    fn tab_and_menu() {
        let mut l = Lab::new((1920, 1080));
        for _ in 2..SCENES {
            l.command(Action::Prev);
        }
        assert!(l.menu.open());
        l.command(Action::Back);
        assert!(!l.menu.open());
        l.command(Action::Next);
        assert_eq!(l.active, 3);
        l.command(Action::Next);
        assert_eq!(l.active, 4);
        l.command(Action::Next);
        assert_eq!(l.active, 5);
        l.command(Action::Next);
        assert_eq!(l.active, 0);
        for _ in 0..100 {
            l.update(1. / 60.);
        }
        assert!(!l.update(1. / 60.));
    }
}

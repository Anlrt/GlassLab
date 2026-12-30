use super::*;
use Action::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Action {
    Wall,
    Toggle,
    Wifi,
    Bluetooth,
    Broadcast,
    Previous,
    Play,
    Next,
    Quiet,
    Clear,
    Tint,
    Display,
    Sound,
}
impl Action {
    pub(super) const ALL: [Self; 13] = [
        Wall, Toggle, Wifi, Bluetooth, Broadcast, Previous, Play, Next, Quiet, Clear, Tint,
        Display, Sound,
    ];
    pub(super) fn rail(self) -> Option<usize> {
        match self {
            Display => Some(0),
            Sound => Some(1),
            _ => None,
        }
    }

    fn neighbour(self, key: KeyCode) -> Self {
        // Explicit spatial neighbours keep full-width rails reachable without a cursor.
        let [left, right, up, down] = match self {
            Wall => [Toggle, Toggle, Sound, Wifi],
            Toggle => [Wall, Wall, Sound, Play],
            Wifi => [Play, Play, Wall, Bluetooth],
            Bluetooth => [Next, Broadcast, Wifi, Quiet],
            Broadcast => [Bluetooth, Previous, Wifi, Quiet],
            Previous => [Broadcast, Play, Toggle, Clear],
            Play => [Previous, Next, Toggle, Clear],
            Next => [Play, Bluetooth, Toggle, Tint],
            Quiet => [Tint, Clear, Bluetooth, Display],
            Clear => [Quiet, Tint, Play, Display],
            Tint => [Clear, Quiet, Next, Display],
            Display => [Display, Display, Quiet, Sound],
            Sound => [Sound, Sound, Display, Wall],
        };
        match key {
            KeyCode::ArrowLeft => left,
            KeyCode::ArrowRight => right,
            KeyCode::ArrowUp => up,
            _ => down,
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Wall => "Сменить обои",
            Toggle => "Пункт управления",
            Bluetooth => "Bluetooth",
            Broadcast => "Трансляция",
            Previous => "Предыдущий трек",
            Play => "Пуск / пауза",
            Next => "Следующий трек",
            Clear => "Материал стекла",
            Tint => "Цвет стекла",
            _ => "",
        }
    }
}

pub(super) struct Rail {
    pub value: Animated,
    pub lift: Animated,
    rest: f32,
}
impl Rail {
    pub(super) fn new(value: f32) -> Self {
        Self {
            value: Animated::new(value, Spring::INTERACTIVE),
            lift: Animated::new(0., Spring::SNAPPY),
            rest: 0.,
        }
    }
    fn set(&mut self, value: f32) {
        self.value
            .animate_to(value.clamp(0., 1.), Spring::INTERACTIVE);
        self.rest = 0.32;
    }
    pub(super) fn step(&mut self, dt: f32, held: bool) -> bool {
        self.rest = (self.rest - dt).max(0.);
        self.lift.animate_to(
            if held || self.rest > 0. { 1. } else { 0. },
            Spring::new(0.28, 0.26),
        );
        self.lift.step(dt) | self.value.step(dt) | (self.rest > 0.)
    }
}

fn toggle(value: &mut Animated) {
    value.animate_to(1. - value.target, Spring::new(0.34, 0.12));
}

impl State {
    pub(super) fn reveal_wall(&mut self) {
        self.caption_time = 1.15;
        self.hint_time = 0.;
    }

    pub(super) fn show(&mut self, open: bool) {
        self.open
            .animate_to(if open { 1. } else { 0. }, Spring::new(0.49, 0.19));
        self.hover = None;
        self.focus = None;
        self.held = None;
        self.anchor = None;
        self.hint_time = 0.;
        for r in &mut self.rails {
            r.rest = 0.;
        }
    }
    pub(super) fn notice(&mut self, message: &str) {
        self.hint = message.into();
        self.hint_time = 1.15;
    }
}

impl Panel {
    fn wall(&mut self, direction: isize) {
        let count = WALLS.len() - usize::from(!self.loaded);
        let s = &mut self.state;
        s.wall = (s.wall as isize + direction).rem_euclid(count as isize) as usize;
        s.reveal_wall();
    }

    fn activate(&mut self, a: Action) {
        let s = &mut self.state;
        match a {
            Wall => self.wall(1),
            Toggle => s.show(s.open.target < 0.5),
            Wifi => toggle(&mut s.wifi),
            Bluetooth => toggle(&mut s.bluetooth),
            Broadcast => toggle(&mut s.broadcast),
            Quiet => toggle(&mut s.quiet),
            Clear => {
                toggle(&mut s.clarity);
                s.notice(if s.clarity.target > 0. {
                    "Прозрачное стекло"
                } else {
                    "Матовое стекло"
                });
            }
            Tint => {
                toggle(&mut s.tint);
                s.notice(if s.tint.target > 0. {
                    "Рубиновое стекло"
                } else {
                    "Без окрашивания"
                });
            }
            Play => s.playing = !s.playing,
            Next => s.track = (s.track + 1) % TRACKS.len(),
            Previous => s.track = (s.track + TRACKS.len() - 1) % TRACKS.len(),
            Display | Sound => {}
        }
    }

    pub(super) fn cancel(&mut self) {
        let s = &mut self.state;
        s.held = None;
        s.anchor = None;
        s.hover = None;
        for r in &mut s.rails {
            r.rest = 0.;
        }
    }

    pub(super) fn pointer(&mut self, p: Option<Vec2>) -> bool {
        let layout = self.layout();
        let s = &mut self.state;
        if let (Some(anchor), Some(p)) = (s.anchor, p) {
            layout.drag(s, p, anchor);
            return true;
        }
        s.hover = p.and_then(|pos| layout.hit(s, pos));
        if p.is_some() && (s.hover.is_some() || s.held.is_some()) {
            s.focus = None;
        }
        if let (Some(a), Some(p)) = (s.held, p)
            && let Some(i) = a.rail()
        {
            s.rails[i].set(layout.fraction(p));
        }
        s.hover.is_some() || p.is_some_and(|p| layout.title(s, p).is_some())
    }

    pub(super) fn press(&mut self, p: Vec2) {
        self.pointer(Some(p));
        let layout = self.layout();
        let s = &mut self.state;
        s.focus = None;
        s.held = s.hover;
        s.anchor = layout.title(s, p);
        if let Some(a) = s.held {
            if let Some(i) = a.rail() {
                if layout.on_track(a, p) {
                    s.rails[i].set(layout.fraction(p));
                } else {
                    s.held = None;
                }
            }
        } else if s.open.target == 0. || !layout.inside(p) {
            s.show(s.open.target < 0.5);
        }
    }

    pub(super) fn release(&mut self) {
        self.state.anchor = None;
        if let Some(a) = self.state.held.take() {
            if let Some(i) = a.rail() {
                // A click can start and end between two refreshes.
                let r = &mut self.state.rails[i];
                r.rest = if r.lift.value < 0.35 { 0.09 } else { 0. };
            } else if self.state.hover == Some(a) {
                self.activate(a);
            }
        }
    }

    fn adjust(&mut self, i: usize, delta: f32) {
        let rail = &mut self.state.rails[i];
        rail.set(rail.value.target + delta);
    }

    pub(super) fn wheel(&mut self, delta: f32) {
        if let Some(i) = self.state.hover.and_then(Action::rail) {
            self.adjust(i, delta * 0.045);
        } else if delta != 0. && self.state.held.is_none() {
            self.wall(if delta > 0. { -1 } else { 1 });
        }
    }

    pub(super) fn key(&mut self, key: KeyCode, repeat: bool) -> bool {
        use KeyCode::*;
        let s = &mut self.state;
        let opened = s.open.target > 0.5;
        let arrow = matches!(key, ArrowUp | ArrowDown | ArrowLeft | ArrowRight);
        if repeat && !arrow {
            return false;
        }
        if key == Escape {
            if !opened {
                return true;
            }
            s.show(false);
            return false;
        }
        if key == Tab {
            s.show(!opened);
            return false;
        }
        if s.held.is_some() || s.anchor.is_some() {
            return false;
        }
        match key {
            KeyR => {
                s.position = None;
            }
            KeyW | PageDown => self.wall(1),
            PageUp => self.wall(-1),
            KeyM => self.activate(Clear),
            KeyT => self.activate(Tint),
            Space | Enter | NumpadEnter if !opened => s.show(true),
            Space | Enter | NumpadEnter => {
                let a = s.focus.or(s.hover).unwrap_or(Toggle);
                self.activate(a)
            }
            _ if arrow => {
                if !opened {
                    s.show(true);
                }
                s.hover = None;
                if let Some(a) = s.focus {
                    if let Some(i) = a.rail()
                        && matches!(key, ArrowLeft | ArrowRight)
                    {
                        self.adjust(i, if key == ArrowLeft { -0.04 } else { 0.04 });
                    } else {
                        s.focus = Some(a.neighbour(key));
                    }
                } else {
                    s.focus = Some(if key == ArrowUp { Sound } else { Wifi });
                }
            }
            _ => {}
        }
        false
    }

    pub(super) fn step(&mut self, dt: f32) -> bool {
        let s = &mut self.state;
        let mut moving = false;
        if let Some([x, y]) = &mut s.position {
            moving |= x.step(dt) | y.step(dt);
        }
        s.caption_time = (s.caption_time - dt).max(0.);
        s.caption.animate_to(
            if s.caption_time > 0. { 1. } else { 0. },
            Spring::new(0.35, 0.2),
        );
        moving |= s.caption.step(dt) | (s.caption_time > 0.);
        for animation in [
            &mut s.open,
            &mut s.wifi,
            &mut s.bluetooth,
            &mut s.broadcast,
            &mut s.quiet,
            &mut s.clarity,
            &mut s.tint,
        ] {
            moving |= animation.step(dt);
        }
        for a in Action::ALL {
            let target = if s.held == Some(a) {
                -1.
            } else if s.focus.or(s.hover) == Some(a) {
                1.
            } else {
                0.
            };
            let emphasis = &mut s.emphasis[a as usize];
            emphasis.animate_to(target, Spring::new(0.22, 0.17));
            moving |= emphasis.step(dt);
            if let Some(i) = a.rail() {
                moving |= s.rails[i].step(dt, s.held == Some(a));
            }
        }
        if s.hint_time > 0. {
            s.hint_time = (s.hint_time - dt).max(0.);
            moving = true;
        }
        moving
    }
}

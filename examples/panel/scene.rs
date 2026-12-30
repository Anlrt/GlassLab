//! All tiles share the dimmed wallpaper. Only the raised lens sees the ink.
use super::*;
use Action::*;
use icons::{Icon, draw as icon};

const WHITE: u32 = 0xffffff;
const BLUE: u32 = 0x087aff;
const INK: u32 = 0x152135;
const WIDTH: f32 = 376.;
const HEADER: f32 = 64.;
const HEIGHT: f32 = HEADER + 474.;
const PAD: f32 = 51.;
const TRACK: f32 = WIDTH - 2. * PAD;
const TILE: f32 = 82.;
const STEP: f32 = 98.;
const TILES: [Action; 11] = [
    Wall, Toggle, Wifi, Bluetooth, Broadcast, Play, Quiet, Clear, Tint, Display, Sound,
];

#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub scale: f32,
    origin: Vec2,
    view: Vec2,
}

impl Layout {
    fn new(size: Size, state: &State) -> Self {
        let pixels = Vec2::new(size.0 as f32, size.1 as f32);
        let scale = (pixels.y / 800.).min(pixels.x / (WIDTH + 48.)).max(0.001);
        let view = pixels / scale;
        let origin = match state.position {
            Some([x, y]) => Vec2::new(x.value, y.value),
            None => Vec2::new(view.x - WIDTH - (view.x * 0.042).clamp(20., 88.), 47.),
        };
        Self {
            scale,
            origin,
            view,
        }
    }
    fn local(self, p: Vec2) -> Vec2 {
        p / self.scale - self.origin
    }
    pub fn title(self, s: &State, p: Vec2) -> Option<Vec2> {
        let q = self.local(p);
        (s.open.target > 0. && q.y >= 0. && q.y <= 48. && q.x >= 0. && q.x < wall_rect(s).x - 4.)
            .then_some(q)
    }

    pub fn drag(self, s: &mut State, p: Vec2, anchor: Vec2) {
        let bounds = self.view - Vec2::new(WIDTH + 14., HEIGHT + 52.);
        let dst = (p / self.scale - anchor).clamp(Vec2::splat(14.), bounds);
        let [x, y] = s.position.get_or_insert_with(|| {
            self.origin
                .to_array()
                .map(|value| Animated::new(value, Spring::INTERACTIVE))
        });
        x.animate_to(dst.x, Spring::INTERACTIVE);
        y.animate_to(dst.y, Spring::INTERACTIVE);
    }

    pub fn inside(self, p: Vec2) -> bool {
        let q = self.local(p);
        (0. ..=WIDTH).contains(&q.x) && (0. ..=HEIGHT).contains(&q.y)
    }
    pub fn fraction(self, p: Vec2) -> f32 {
        ((self.local(p).x - PAD) / TRACK).clamp(0., 1.)
    }
    // Keep the label out of the drag target. The whole row still accepts
    // wheel input, including the icons that take the value to either end.
    pub fn on_track(self, a: Action, p: Vec2) -> bool {
        self.local(p).y >= rest(a).y + 32.
    }
    pub fn point(self, a: Action, fraction: f32) -> Vec2 {
        let r = rest(a);
        let p = if a.rail().is_some() {
            Vec2::new(PAD + fraction * TRACK, r.y + 54.)
        } else {
            r.center()
        };
        (self.origin + p) * self.scale
    }
    pub fn hit(self, s: &State, p: Vec2) -> Option<Action> {
        let p = self.local(p);
        TILES.iter().copied().find_map(|a| {
            if !header(a) && (s.open.target == 0. || s.open.value < 0.6) {
                return None;
            }
            let r = if a == Wall { wall_rect(s) } else { rest(a) };
            if !Glass::new(r).shape(shape(a, 1.)).contains(p) {
                return None;
            }
            if a == Play && p.y > r.y + 119. {
                if p.x < r.x + 63. {
                    return Some(Previous);
                }
                if p.x > r.x + 117. {
                    return Some(Next);
                }
            }
            Some(a)
        })
    }
}

impl Panel {
    pub(super) fn layout(&self) -> Layout {
        Layout::new(self.size, &self.state)
    }
}

fn wall_rect(s: &State) -> Rect {
    let mut r = rest(Wall);
    let extra = s.caption.value * (14. + 10. * WALLS[s.wall].1.chars().count() as f32);
    r.x -= extra;
    r.width += extra;
    r
}

fn header(a: Action) -> bool {
    matches!(a, Wall | Toggle)
}
fn rest(a: Action) -> Rect {
    let square = |x: f32, row: f32| Rect::new(x * STEP, HEADER + row * STEP, TILE, TILE);
    match a {
        Wall => Rect::new(WIDTH - 100., 0., 44., 44.),
        Toggle => Rect::new(WIDTH - 44., 0., 44., 44.),
        Wifi => Rect::new(0., HEADER, 180., TILE),
        Bluetooth => square(0., 1.),
        Broadcast => square(1., 1.),
        Previous | Play | Next => Rect::new(2. * STEP, HEADER, 180., 180.),
        Quiet => Rect::new(0., HEADER + 2. * STEP, 180., TILE),
        Clear => square(2., 2.),
        Tint => square(3., 2.),
        Display => Rect::new(0., HEADER + 3. * STEP, WIDTH, TILE),
        Sound => Rect::new(0., HEADER + 4. * STEP, WIDTH, TILE),
    }
}
fn shape(a: Action, scale: f32) -> Shape {
    match a {
        Play => Shape::Rounded(40. * scale),
        Sound | Display => Shape::Rounded(32. * scale),
        _ => Shape::Capsule,
    }
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |shift: u32| {
        let x = ((a >> shift) & 255) as f32;
        let y = ((b >> shift) & 255) as f32;
        ((x + (y - x) * t.clamp(0., 1.)).round() as u32) << shift
    };
    ch(16) | ch(8) | ch(0)
}

// Fading refraction, shadow, tint and blur together gives a neutral sheet at
// zero without allocating an offscreen group just to change its opacity.
fn tile(s: &State, a: Action, amount: f32) -> Material {
    let clear = s.clarity.value.clamp(0., 1.);
    let tint = s.tint.value.clamp(0., 1.);
    let large = matches!(a, Play | Display | Sound);
    let mut m = Material::clear().refractions(
        Refraction::new((9. + 6. * clear) * amount, 4.6),
        Refraction::new((20. + 3. * clear) * amount, 4.5),
    );
    m.refraction = 0.76 * amount;
    m.dispersion = 0.046;
    m.frost = (if large { 11. } else { 8. }) * (1. - clear) * amount;
    m.specular = (if large { 0.30 } else { 0.42 }) * amount;
    m.dim = 0.012 * amount;
    m.finish.transition = 7.5;
    m.finish.adaptation = (if WALLS[s.wall].0 == 3 { 0.72 } else { 0.23 }) * amount;
    m.finish.edge_frost = 0.04;
    m.finish.bleed = 0.034 * amount;
    m.finish.key = 1.24;
    m.finish.fill = 0.43;
    m.shadow.offset_y = 5.;
    m.shadow.blur = 9.;
    m.shadow.opacity = 0.044 * amount;
    let colored = if a == Play { 0.43 } else { 0.17 };
    let glaze = 0.012 - 0.007 * clear;
    m.tinted(Color::hex(WHITE).with_alpha(amount * glaze)).mix(
        m.tinted(Color::hex(0xe20632).with_alpha(amount * colored)),
        tint,
    )
}

struct Tile {
    action: Action,
    rect: Rect,
    scale: f32,
    alpha: f32,
    select: f32,
}
impl Tile {
    fn new(a: Action, s: &State) -> Self {
        let r = if a == Wall { wall_rect(s) } else { rest(a) };
        let e = s.emphasis[a as usize].value;
        let progress = if header(a) {
            1.
        } else {
            // The far end of the stack trails the control at the top.
            let delay = 0.27 * r.center().y / HEIGHT;
            ((s.open.value - delay) / (1. - delay)).clamp(0., 1.045)
        };
        let alpha = (progress * 1.35).clamp(0., 1.);
        let entrance = 1. - progress;
        let move_by = (rest(Toggle).center() - r.center()) * (0.14 * entrance);
        let select = if s.focus == Some(a) { e.max(0.) } else { 0. };
        let pulse = if matches!(a, Display | Sound) {
            0.
        } else if a == Play {
            0.009
        } else {
            0.034
        };
        let scale = 1. - 0.235 * entrance + e * pulse + select * pulse;
        let rect = Rect::centered(r.center() + move_by, Vec2::new(r.width, r.height) * scale);
        Self {
            action: a,
            rect,
            scale,
            alpha,
            select,
        }
    }
    fn at(&self, x: f32, y: f32) -> Vec2 {
        Vec2::new(self.rect.x, self.rect.y) + Vec2::new(x, y) * self.scale
    }
    fn label(&self, c: &mut Canvas, text: &str, at: [f32; 2], size: f32, ink: Ink) {
        let p = self.at(at[0], at[1]);
        c.morph_text(
            text,
            p.to_array(),
            size,
            ink,
            self.scale,
            0.07 * (1. - self.alpha),
            1. - self.alpha,
        );
    }
    fn paint(&self, c: &mut Canvas, s: &State) {
        let a = self.action;
        let k = self.scale;
        let p = self.rect.center();
        let opacity = self.alpha;
        let selected = match a {
            Bluetooth => s.bluetooth.value,
            Broadcast => s.broadcast.value,
            Toggle => s.open.value,
            Clear => s.clarity.value,
            Tint => s.tint.value,
            _ => 0.,
        }
        .clamp(0., 1.);
        let hot = s.emphasis[a as usize].value.max(0.);
        let fill = selected.max(0.04 * hot).max(self.select);
        if fill > 0. {
            c.fill_shape(self.rect, shape(a, k), Ink(WHITE, opacity * fill.min(1.)));
        }
        let fg = mix(WHITE, INK, self.select);
        let ink = Ink(fg, opacity);
        match a {
            Wifi | Quiet => {
                let wifi = a == Wifi;
                let active = if wifi { s.wifi.value } else { s.quiet.value }.clamp(0., 1.);
                let center = self.at(42., 41.);
                let accent = if wifi { BLUE } else { 0x6050ee };
                c.dot(
                    center.x,
                    center.y,
                    24. * k,
                    Ink(
                        mix(WHITE, accent, self.select),
                        opacity * (0.18 + 0.82 * active),
                    ),
                );
                icon(
                    c,
                    if wifi { Icon::Wifi } else { Icon::Moon },
                    center,
                    23. * k,
                    Ink(mix(mix(WHITE, accent, active), WHITE, self.select), opacity),
                );
                if wifi {
                    self.label(c, "Wi-Fi", [77., 30.], 19., ink);
                    self.label(
                        c,
                        if s.wifi.target > 0. {
                            "Home"
                        } else {
                            "Выкл."
                        },
                        [77., 52.],
                        17.,
                        Ink(fg, opacity * 0.66),
                    );
                } else {
                    self.label(c, "Фокус", [77., 41.], 19., ink);
                }
            }
            Play => {
                cover(c, self, s.track);
                let (title, artist) = TRACKS[s.track];
                self.label(c, title, [18., 90.], 19., ink);
                self.label(c, artist, [18., 112.], 16., Ink(fg, opacity * 0.65));
                let play = if s.playing { Icon::Pause } else { Icon::Play };
                for (id, x, glyph) in [
                    (Previous, 40., Icon::Previous),
                    (Play, 90., play),
                    (Next, 140., Icon::Next),
                ] {
                    let center = self.at(x, 146.);
                    let e = s.emphasis[id as usize].value;
                    if id != Play && e.abs() > 0.01 {
                        c.dot(
                            center.x,
                            center.y,
                            20. * k,
                            Ink(WHITE, opacity * 0.27 * e.abs()),
                        );
                    }
                    icon(
                        c,
                        glyph,
                        center,
                        (if id == Play { 26. } else { 24. }) * k * (1. + 0.08 * e),
                        ink,
                    );
                }
            }
            Display | Sound => {
                let sound = a == Sound;
                let rail = &s.rails[usize::from(sound)];
                let v = rail.value.value.clamp(0., 1.);
                self.label(
                    c,
                    if sound { "Звук" } else { "Яркость" },
                    [21., 23.],
                    18.5,
                    ink,
                );
                for (x, glyph, size) in if sound {
                    [(26., Icon::Mute, 16.), (WIDTH - 26., Icon::Speaker, 21.)]
                } else {
                    [(26., Icon::Sun, 16.), (WIDTH - 26., Icon::Sun, 21.)]
                } {
                    icon(c, glyph, self.at(x, 54.), size * k, ink);
                }
                let pos = self.at(PAD, 54.);
                let h = 10. * k;
                c.fill(
                    Rect::new(pos.x, pos.y - h * 0.5, TRACK * k, h),
                    h * 0.5,
                    Ink(fg, opacity * 0.126),
                );
                if v > 0. {
                    c.fill(
                        Rect::new(pos.x, pos.y - h * 0.5, TRACK * k * v, h),
                        h * 0.5,
                        Ink(fg, opacity * 0.94),
                    );
                }
            }
            _ => {
                let (glyph, accent) = match a {
                    Wall => (Icon::Wallpaper, INK),
                    Toggle => (Icon::Control, INK),
                    Bluetooth => (Icon::Bluetooth, BLUE),
                    Broadcast => (Icon::Broadcast, BLUE),
                    Tint => (Icon::Palette, 0xd7053a),
                    _ => (Icon::Glass, BLUE),
                };
                let center = if a == Wall {
                    let t = s.caption.value.clamp(0., 1.);
                    if t > 0.01 {
                        c.morph_text(
                            WALLS[s.wall].1,
                            self.at(42., 22.).to_array(),
                            18.,
                            Ink(fg, t),
                            k * t,
                            0.08 * (1. - t),
                            1. - t,
                        );
                    }
                    self.at(22., 22.)
                } else {
                    p
                };
                icon(
                    c,
                    glyph,
                    center,
                    k * if header(a) { 23. } else { 34. },
                    Ink(mix(fg, accent, selected), opacity),
                );
            }
        }
    }

    fn lens(&self, rail: &Rail) -> Option<Glass> {
        let rise = rail.lift.value * self.alpha;
        if rise < 0.01 {
            return None;
        }
        let v = rail.value.value.clamp(0., 1.);
        let span = Vec2::new(10. + 39. * rise, 10. + 19. * rise);
        let center = self.at(PAD + span.x * 0.5 + (TRACK - span.x) * v, 54.);
        let mut m = Material::clear().refractions(
            Refraction::new(12. * rise, 3.),
            Refraction::new(1.2 * rise, 2.4),
        );
        m.refraction = 0.96 * rise;
        m.dispersion = 0.075;
        m.specular = rise;
        m.finish.key = 1.8;
        m.finish.fill = 1.65;
        m.shadow.offset_y = 4.;
        m.shadow.blur = 5.;
        m.shadow.opacity = 0.24 * rise;
        let speed = rail.value.velocity.clamp(-4., 4.);
        Some(
            Glass::new(Rect::centered(center, span * self.scale))
                .material(m)
                .deform(Vec2::new(0.018 * speed.abs(), 0.))
                .flow(Vec2::new(-0.034 * speed, 0.)),
        )
    }
}

// Draw each row of the sleeve inside its rounded silhouette. Flat colour
// bands share the same grid at fractional scales, including during entry.
fn cover(c: &mut Canvas, t: &Tile, index: usize) {
    let (a, b, disc, sea) = [
        (0xd11462, 0xff9634, 0xffe890, 0x640d4f),
        (0x201456, 0xbb47b2, 0xfddfff, 0x130e3c),
        (0x116bb3, 0x6aebdb, 0xffefbc, 0x123861),
    ][index];
    let center = t.at(46., 44.);
    let k = t.scale;
    let alpha = t.alpha;
    c.fill(
        Rect::centered(center, Vec2::splat(56. * k)),
        14. * k,
        Ink(a, alpha),
    );
    let sweep = |y: f32| (196. - (y.abs() - 14.).max(0.).powi(2)).max(0.).sqrt() + 14.;
    for i in 0..28 {
        let y = 2. * i as f32 - 27.;
        let w = sweep(y) - 0.25;
        let color = mix(a, b, ((y + 27.) / 37.).min(1.));
        c.line(
            (center + Vec2::new(-w + 1., y) * k).to_array(),
            (center + Vec2::new(w - 1., y) * k).to_array(),
            2.6 * k,
            Ink(color, alpha),
        );
    }
    c.dot(
        center.x + 3. * k,
        center.y - 4. * k,
        14.5 * k,
        Ink(disc, alpha),
    );
    for i in 0..10 {
        let y = 0.5 + i as f32 * 2.7;
        let w = sweep(y + 1.) - 1.6;
        let height = (0.7 + i as f32 * 0.19) * k;
        c.line(
            (center + Vec2::new(-w, y) * k).to_array(),
            (center + Vec2::new(w, y) * k).to_array(),
            height,
            Ink(sea, alpha),
        );
    }
}

pub(super) fn draw(frame: &mut Composition, s: &State, l: Layout) {
    let mut root = frame.root();
    let open = s.open.value.clamp(0., 1.);
    let shade = (0.26 + 0.39 * (1. - s.rails[0].value.value) + 0.18 * s.quiet.value) * open;
    if shade > 0. {
        root.content(|c| {
            c.fill(
                Rect::new(0., 0., l.view.x, l.view.y),
                0.,
                Ink(0x020614, shade),
            )
        });
    }
    root.group(l.origin, |ui| {
        let tiles = TILES.map(|a| Tile::new(a, s));
        for t in &tiles {
            if t.alpha > 0.001 {
                ui.glass(
                    Glass::new(t.rect)
                        .shape(shape(t.action, t.scale))
                        .material(tile(s, t.action, t.alpha)),
                );
            }
        }
        ui.content(|c| {
            if open > 0. {
                c.morph_text(
                    "Пункт управления",
                    [2., 22.],
                    22.,
                    Ink(WHITE, open * (1. - s.caption.value * 2.).clamp(0., 1.)),
                    0.94 + 0.06 * open,
                    0.,
                    1. - open,
                );
            }
            for t in &tiles {
                if t.alpha > 0.001 {
                    t.paint(c, s);
                }
            }
            let text = if s.hint_time > 0. {
                s.hint.as_str()
            } else if s.caption_time > 0. {
                ""
            } else {
                s.focus.or(s.hover).map_or("", Action::label)
            };
            if !text.is_empty() {
                let alpha = if s.hint_time > 0. {
                    (s.hint_time * 5.).min(1.)
                } else {
                    open
                };
                let y = if s.open.target > 0. {
                    HEIGHT + 32.
                } else {
                    85.
                };
                c.text(
                    text,
                    [WIDTH * 0.5, y + 1.],
                    18.,
                    Ink(0x000008, 0.32 * alpha),
                    true,
                    0.5,
                );
                c.text(
                    text,
                    [WIDTH * 0.5, y],
                    18.,
                    Ink(WHITE, alpha * 0.94),
                    true,
                    0.5,
                );
            }
        });
        for t in &tiles {
            if let Some(i) = t.action.rail()
                && let Some(lens) = t.lens(&s.rails[i])
            {
                ui.glass(lens);
            }
        }
    });
}

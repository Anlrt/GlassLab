use super::model::{Hit, Lab, TRAVEL};
use glass_lab::{
    Profile,
    optics::{Glass, Material, Rect, Scene, Shape, Vec2},
    view::{Canvas, Drawing, Ink, OpticalModel},
};
pub(super) const WHITE: Ink = Ink(0xf8fcff, 1.);
pub(super) const SOFT: Ink = Ink(0xd3e0f6, 1.);
pub(super) const MINT: Ink = Ink(0x99ffed, 1.);
const DARK: Ink = Ink(0x072331, 1.);
const MUTED: Ink = Ink(0xb7c9e6, 1.);
fn b(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y, w, h)
}
pub(super) fn box_at(x: f32, y: f32, w: f32, h: f32) -> Rect {
    b(x - w * 0.5, y - h * 0.5, w, h)
}
fn panel(scene: &mut Scene, r: Rect, radius: f32) {
    let mut m = Profile::matte().material();
    m.frost = 24.;
    m.dim = 0.56;
    m.depth = 20.;
    m.specular = 0.55;
    scene.add(Glass::new(r).shape(Shape::Rounded(radius)).material(m));
}
fn accent(scene: &mut Scene, rect: Rect, depth: f32) {
    let mut m = Material::clear();
    m.depth = depth;
    m.specular = 0.54;
    m.refraction = 0.68;
    m.shadow.offset_y = 2.;
    m.shadow.blur = 6.;
    m.shadow.opacity = 0.30;
    scene.add(Glass::new(rect).material(m));
}
pub(super) fn icon(c: &mut Canvas, name: &str, x: f32, y: f32, s: f32, ink: Ink) {
    let xy = |a: f32, b: f32| [x + a * s / 24., y + b * s / 24.];
    let path = |c: &mut Canvas, points: &[[f32; 2]]| {
        for seg in points.windows(2) {
            c.line(
                xy(seg[0][0], seg[0][1]),
                xy(seg[1][0], seg[1][1]),
                s * 0.08,
                ink,
            );
        }
    };
    let ring = |c: &mut Canvas, u: f32, v: f32, r: f32| {
        let [cx, cy] = xy(u, v);
        let r = r * s / 24.;
        c.outline(box_at(cx, cy, 2. * r, 2. * r), r, s * 0.081, ink);
    };
    match name {
        "panel" => {
            for (u, v) in [(-6., 3.), (0., -4.), (6., 1.)] {
                path(c, &[[u, -9.], [u, 9.]]);
                let [a, b] = xy(u, v);
                c.dot(a, b, s * 0.116, ink);
            }
        }
        "wifi" => {
            for r in [6., 10.5, 15.] {
                for i in -6..6 {
                    let pt = |n: i32| {
                        let t = n as f32 * 0.136;
                        xy(r * t.sin(), 8. - r * t.cos())
                    };
                    c.line(pt(i), pt(i + 1), s * 0.085, ink);
                }
            }
            c.dot(x, y + s / 3., s * 0.07, ink);
        }
        "bluetooth" => path(
            c,
            &[
                [-6., -5.],
                [6., 5.],
                [0., 10.],
                [0., -10.],
                [6., -5.],
                [-6., 5.],
            ],
        ),
        "hdr" => {
            c.outline(box_at(x, y, s * 0.90, s * 0.65), s * 0.14, s * 0.08, ink);
            ring(c, 0., 0., 4.);
            for i in 0..4 {
                let h = (16. - (i as f32).powi(2)).sqrt();
                path(c, &[[i as f32, -h], [i as f32, h]]);
            }
        }
        "sun" => {
            ring(c, 0., 0., 5.);
            for i in 0..8 {
                let v = Vec2::from_angle(i as f32 * std::f32::consts::FRAC_PI_4);
                c.line(
                    xy(v.x * 8., v.y * 8.),
                    xy(v.x * 10., v.y * 10.),
                    s * 0.087,
                    ink,
                );
            }
        }
        "volume" => {
            path(
                c,
                &[
                    [-9., -3.],
                    [-6., -3.],
                    [-1., -8.],
                    [-1., 8.],
                    [-6., 3.],
                    [-9., 3.],
                    [-9., -3.],
                ],
            );
            path(c, &[[3., -3.], [4., 0.], [3., 3.]]);
            path(c, &[[6., -6.], [8., -3.], [8.5, 0.], [8., 3.], [6., 6.]]);
        }
        "web" => {
            ring(c, 0., 0., 9.);
            path(c, &[[-9., 0.], [9., 0.]]);
            for d in [-1., 1.] {
                path(
                    c,
                    &[
                        [0., -9.],
                        [3. * d, -5.],
                        [4. * d, 0.],
                        [3. * d, 5.],
                        [0., 9.],
                    ],
                );
            }
        }
        "chat" => {
            path(
                c,
                &[
                    [-9., -8.],
                    [9., -8.],
                    [9., 5.],
                    [-1., 5.],
                    [-6., 9.],
                    [-6., 5.],
                    [-9., 5.],
                    [-9., -8.],
                ],
            );
            path(c, &[[-4., -1.5], [4., -1.5]]);
        }
        "lens" => {
            ring(c, 0., 0., 9.5);
            path(c, &[[-5., -1.], [-4., -3.], [-2., -4.5]]);
        }
        "union" => {
            ring(c, -4., 1., 6.9);
            ring(c, 4., -1., 6.9);
        }
        "menu" => {
            c.outline(box_at(x, y, s * 0.84, s * 0.76), s * 0.17, s * 0.08, ink);
            path(c, &[[-5., -2.], [5., -2.]]);
            path(c, &[[-5., 2.], [1., 2.]]);
        }
        "switch" => {
            c.outline(box_at(x, y, s * 0.98, s * 0.62), s * 0.31, s * 0.08, ink);
            c.dot(x + s * 0.18, y, s * 0.16, ink);
        }
        "reset" => {
            let mut p = vec![];
            for i in 0..=24 {
                let a = -2.5 + i as f32 * 0.223;
                p.push([8.3 * a.cos(), 8.3 * a.sin()]);
            }
            path(c, &p);
            path(c, &[[-7., -10.], [-7., -4.], [-1., -4.]]);
        }
        "save" => {
            path(c, &[[0., -9.], [0., 3.]]);
            path(c, &[[-5., -1.], [0., 4.], [5., -1.]]);
            path(c, &[[-9., 4.], [-9., 8.], [9., 8.], [9., 4.]]);
        }
        "paper" => {
            c.outline(box_at(x, y, s * 0.88, s * 0.78), s * 0.15, s * 0.08, ink);
            path(c, &[[-9., 5.], [-5., 1.], [-2., 4.], [4., -2.], [9., 3.]]);
            c.dot(x - s * 0.19, y - s * 0.15, s * 0.072, ink);
        }
        "expand" => {
            for a in [-1., 1.] {
                for d in [-1., 1.] {
                    path(c, &[[a * 4., d * 9.], [a * 9., d * 9.], [a * 9., d * 4.]]);
                }
            }
        }
        "play" => {
            for i in 0..12 {
                let h = (12 - i) as f32 * 0.63;
                let u = i as f32 - 5.;
                c.line(xy(u, -h), xy(u, h), s * 0.069, ink);
            }
        }
        "pause" => {
            for a in [-3.6, 3.6] {
                c.line(xy(a, -7.), xy(a, 7.), s * 0.18, ink);
            }
        }
        "tick" => path(c, &[[-7., 0.], [-2., 5.], [7., -5.]]),
        "close" => {
            path(c, &[[-6., -6.], [6., 6.]]);
            path(c, &[[-6., 6.], [6., -6.]]);
        }
        "move" => {
            for a in [-1., 1.] {
                path(c, &[[a * 6., -3.], [a * 9., 0.], [a * 6., 3.]]);
                path(c, &[[-3., a * 6.], [0., a * 9.], [3., a * 6.]]);
            }
        }
        "brand" => {
            for (j, (r, angle)) in [(10., 0.8f32), (7., 1.55), (4., 2.35)]
                .into_iter()
                .enumerate()
            {
                let mut p = vec![];
                for i in 0..=36 {
                    let a = angle + i as f32 * 0.143;
                    let xx = r * a.cos();
                    let yy = r * a.sin();
                    p.push([xx * 0.88 + yy * 0.2, yy - xx * 0.25]);
                }
                for seg in p.windows(2) {
                    c.line(
                        xy(seg[0][0], seg[0][1]),
                        xy(seg[1][0], seg[1][1]),
                        s * 0.079,
                        Ink([0xb4fff3, 0x71ddff, 0xbfbaff][j], 1.),
                    );
                }
            }
        }
        _ => {}
    }
}
impl Lab {
    pub fn draw(&mut self, api: &str) -> Drawing {
        let l = self.layout;
        let (w, h) = (l.w, l.h);
        let mut f = Drawing::new(l.size, l.scale, self.backdrop);
        self.targets.clear();
        f.scene.set_light_angle(self.light.value);
        f.accents.set_light_angle(self.light.value);
        if self.active != 4 {
            self.sample(&mut f);
        }
        // Keep the original framing of the four reference captures.
        let full_nav = !self.reference_layout || self.active == 4;
        let (s, c) = (&mut f.scene, &mut f.ink);
        if !self.hidden {
            icon(c, "brand", 62., 59., 44., MINT);
            c.text("Glass Lab", [96., 57.], 29., WHITE, true, 0.);
            let cx = w * 0.5;
            let count = if full_nav { 5 } else { 4 };
            let start_x = cx - 73. * (count - 1) as f32;
            let bar = box_at(cx, 59., 12. + 146. * count as f32, 62.);
            panel(s, bar, 31.);
            let sx = start_x + 146. * self.tab.value;
            let stretch = self.tab.velocity.abs().min(9.) * 3.;
            let tab = box_at(sx, 59., 144. + stretch, 48. - stretch * 0.17);
            f.underlay.fill(tab, 24., Ink(0x74dcea, 0.19));
            if self.layered {
                accent(&mut f.accents, tab, 10.);
            }
            for (i, (glyph, label)) in [
                ("lens", "Линза"),
                ("union", "Слияние"),
                ("menu", "Меню"),
                ("switch", "Тумблер"),
                ("panel", "Панель"),
            ]
            .into_iter()
            .take(count)
            .enumerate()
            {
                let x = start_x + i as f32 * 146.;
                let color = if i == self.active { MINT } else { SOFT };
                let start = x - if i == 1 || i == 3 || i == 4 { 48. } else { 38. };
                icon(c, glyph, start, 59., 21., color);
                c.text(label, [start + 19., 58.], 18., color, true, 0.);
                self.targets.push((box_at(x, 59., 146., 55.), Hit::Tab(i)));
            }
            for (x, r, hit, name) in [
                (w - 160., 54., Hit::Wallpaper, "paper"),
                (w - 68., 26., Hit::Fullscreen, "expand"),
            ] {
                let rect = box_at(x, 59., r * 2., 52.);
                panel(s, rect, 26.);
                icon(
                    c,
                    name,
                    if hit == Hit::Wallpaper { x - 23. } else { x },
                    59.,
                    22.,
                    WHITE,
                );
                if hit == Hit::Wallpaper {
                    c.text("Фон", [x - 3., 58.], 18., WHITE, true, 0.);
                }
                self.targets.push((rect, hit));
            }
            self.inspector(s, c, &mut f.underlay, &mut f.accents);
            let play = b(42., h - 87., 165., 50.);
            panel(s, play, 25.);
            icon(
                c,
                if self.playing() { "pause" } else { "play" },
                71.,
                h - 62.,
                20.,
                MINT,
            );
            c.text(
                if self.frozen {
                    "Дальше"
                } else if self.auto {
                    "Пауза"
                } else {
                    "Анимация"
                },
                [94., h - 63.],
                17.,
                WHITE,
                true,
                0.,
            );
            self.targets.push((play, Hit::Auto));
            let caption = if self.frozen {
                if self.pad {
                    "L3 — шаг    R3 — продолжить"
                } else {
                    "Точка — шаг    P — продолжить"
                }
            } else if self.auto {
                if self.pad {
                    "Треугольник / Y — пауза"
                } else {
                    "Пробел — пауза"
                }
            } else {
                match self.active {
                    0 => "Перетащите линзу по фону",
                    1 => "Соедините капли и разведите их",
                    2 if self.menu.open() => "Перетащите меню за заголовок",
                    3 => "Нажмите или потяните за тумблер",
                    4 => "↑ ↓  Выбор      ← →  Настройка      Enter / A  Действие",
                    _ => "Нажмите на стекло, чтобы раскрыть меню",
                }
            };
            c.text(caption, [233., h - 63.], 17., SOFT, false, 0.);
            let stats = if self.refresh_millihertz != 0 {
                let hz = self.refresh_millihertz as f32 / 1000.;
                let mut label = format!("{api}   ·   {} × {}   ·   {hz:.1} Гц", l.size.0, l.size.1);
                if self.fps != 0 {
                    use std::fmt::Write;
                    let _ = write!(label, "   ·   {} FPS", self.fps);
                }
                label
            } else if self.fps == 0 {
                format!("{api}     ·     {} × {}", l.size.0, l.size.1)
            } else {
                format!(
                    "{api}     ·     {} × {}     ·     {} FPS",
                    l.size.0, l.size.1, self.fps
                )
            };
            c.text(&stats, [w - 111., h - 63.], 15., MUTED, true, 1.);
            let help = box_at(w - 67., h - 62., 42., 42.);
            c.outline(help, 21., 1.3, Ink(0xbad5f6, 0.5));
            c.text("?", [w - 67., h - 63.], 21., WHITE, true, 0.5);
            self.targets.push((help, Hit::Help));
        }
        let c = if self.active == 4 {
            self.quick_draw(&mut f)
        } else {
            &mut f.ink
        };
        if self.help {
            c.fill(b(0., 0., w, h), 0., Ink(0x000618, 0.69));
            let x = w / 2. - 277.;
            let y = h / 2. - 253.;
            c.fill(b(x, y, 554., 506.), 38., Ink(0x101f38, 0.98));
            c.text("Управление", [x + 38., y + 44.], 29., WHITE, true, 0.);
            icon(c, "close", x + 503., y + 45., 25., SOFT);
            let shortcuts = [
                (
                    if full_nav {
                        "1  /  2  /  3  /  4  /  5"
                    } else {
                        "1  /  2  /  3  /  4"
                    },
                    "Сменить сцену",
                ),
                (
                    "Enter  /  A",
                    if full_nav {
                        "Тумблер или микшер"
                    } else {
                        "Переключить тумблер"
                    },
                ),
                ("Пробел", "Анимация"),
                ("P  /  R3", "Пауза или продолжение"),
                ("Точка  /  L3", "Шаг на 1/60 секунды"),
                ("M  /  F", "Материал  /  фон"),
                ("L  /  View, Create", "Стекло на элементах управления"),
                ("Tab  /  F11", "Скрыть панели  /  полный экран"),
                ("S  /  R", "Сохранить профиль  /  сбросить"),
                ("Перетащить в окно", "PNG, JPEG или профиль JSON"),
                ("LB  /  RB, стик", "Сменить сцену, двигать линзу"),
                ("Крестовина", "Выбор и настройка параметра"),
                ("A  /  B", "Действие  /  назад"),
                ("X  /  Y", "Сброс  /  анимация"),
                ("V  /  Start, Menu", "Сравнить оптику с версией 0.3.0"),
            ];
            let count = shortcuts.len() - usize::from(self.reference_layout);
            let step = 390. / count as f32;
            for (j, (a, d)) in shortcuts.into_iter().take(count).enumerate() {
                let row = y + 106. + j as f32 * step;
                c.text(a, [x + 38., row], 16., MINT, true, 0.);
                c.text(d, [x + 230., row], 17., WHITE, false, 0.);
            }
        }
        if self.message_time > 0. {
            c.fill(
                box_at(w / 2., h - 117., 522., 48.),
                24.,
                Ink(0x08182b, 0.93),
            );
            c.text(&self.toast, [w / 2., h - 118.], 16., MINT, true, 0.5);
        }
        f.finish()
    }

    fn sample(&mut self, f: &mut Drawing) {
        let c = &mut f.ink;
        let l = self.layout;
        let (x, y) = (l.center.x, l.center.y);
        let p = self.position() + self.fluid.offset();
        // A single contour survives every tab change, including mid-flight reversals.
        let morph = self.morph.value.clamp(0., 1.);
        let slide = self.switch_mix.value.clamp(0., 1.);
        let switch = self.switch.value;
        // The entire track is ordinary vector ink. Glass samples its real colors
        // after it has been painted, including the two state symbols.
        let track = l.track();
        let s = if slide > 0.001 {
            let rail = &mut f.underlay;
            let opacity = slide * slide;
            let on = switch.clamp(0., 1.);
            rail.fill(track, 74., Ink(0x071832, 0.93 * opacity));
            rail.fill(track, 74., Ink(0x12d6ae, opacity * on));
            rail.line(
                [x - TRAVEL, y - 18.],
                [x - TRAVEL, y + 18.],
                7.,
                Ink(0xf3ffff, opacity * 0.88 * on),
            );
            rail.outline(
                box_at(x + TRAVEL, y, 40., 40.),
                20.,
                6.,
                Ink(0xf3ffff, opacity * 0.86 * (1. - on)),
            );
            &mut f.accents
        } else {
            &mut f.scene
        };
        let k = self.menu.progress();
        let merge = self.merge.value.max(0.);
        let d = self.fluid.diameter(merge, p - l.center) * (1. + 0.035 * self.held.value);
        let menu = self
            .menu
            .frame(box_at(x, y + 100., 82., 82.), box_at(x, y, 366., 292.));
        let dest = Vec2::new(x + (switch * 2. - 1.) * TRAVEL, y);
        let u = (p + (menu.center() - l.center) * morph).lerp(dest, slide);
        let mix = |from: f32, to: f32| from + (to - from) * morph;
        let pull = 10. * self.held.value;
        let width = mix(d, menu.width) * (1. - slide) + (228. + pull) * slide;
        let height = mix(d, menu.height) * (1. - slide) + (198. - pull * 0.3) * slide;
        let r = box_at(u.x, u.y, width, height);
        let m = self.material();
        let base = Material {
            dim: m.dim.max(0.39 * k * morph),
            frost: m.frost.max(10. * k * morph),
            ..m
        };
        let cluster = s.add_container(super::fluid::SPACING, 0);
        if merge > 0.01 {
            for part in self.fluid.satellites(merge, l.center) {
                s.add(part.material(base).container(cluster));
            }
        }
        s.add(self.surface(r).material(base).container(cluster));
        if self.active == 3 {
            self.targets.push((r, Hit::Switch));
        } else {
            self.targets.push((
                r,
                if self.active == 2 {
                    Hit::Menu
                } else {
                    Hit::Lens
                },
            ));
        }
        if !self.hidden && !self.auto && morph + slide < 1. {
            let opacity = (1. - morph - slide).powi(5);
            icon(c, "move", u.x, u.y + 1., 34., Ink(0x07192f, 0.55 * opacity));
            icon(c, "move", u.x, u.y, 34., Ink(0xffffff, 0.96 * opacity));
        }
        if morph > 0. {
            let a = self.menu.opacity() * morph;
            if a < morph {
                for dx in [-12., 0., 12.] {
                    c.dot(u.x + dx, u.y, 3.3, Ink(0xffffff, morph - a));
                }
            }
            if a > 0.001 {
                let t = (r.width / 366.).min(r.height / 292.);
                let lag = self.menu.lag();
                let drift = Vec2::new(self.lens[0].velocity, self.lens[1].velocity)
                    .clamp_length_max(1050.)
                    * (0.008 * t);
                let u = u - drift;
                let bend = lag * 1.35 - drift.y * 0.015;
                let origin = u.x - 147. * t;
                let line = |v: f32| u.y + v * t + lag * (v * 0.19 + 17.) * t - drift.y * v * 0.002;
                c.reveal_text(
                    "Выберите фон",
                    [origin, line(-100.)],
                    24.,
                    Ink(0xffffff, a),
                    t,
                    bend,
                );
                icon(
                    c,
                    "close",
                    u.x + 140. * t,
                    line(-99.),
                    23. * t,
                    Ink(0xffffff, a),
                );
                for (j, name) in ["Аврора", "Закат", "Координатная сетка"].iter().enumerate()
                {
                    let cy = line(-34. + j as f32 * 63.);
                    let row = box_at(u.x, cy, 318. * t, 54. * t);
                    if self.selected_paper == Some(j as u32) {
                        c.outline(row, 23. * t, 1.8, Ink(0x9fffe7, a));
                    }
                    if self.backdrop == j as u32 {
                        c.fill(row, 23. * t, Ink(0xa6ecff, 0.16 * a));
                        icon(c, "tick", u.x + 128. * t, cy, 23. * t, Ink(0x96fff0, a));
                    }
                    c.dot(
                        origin + 18. * t,
                        cy,
                        12. * t,
                        Ink([0x83ddff, 0xff9b82, 0x7b88ae][j], a),
                    );
                    c.reveal_text(name, [origin + 46. * t, cy], 18., Ink(0xffffff, a), t, bend);
                    if self.active == 2 && self.menu.open() && k * morph > 0.7 {
                        self.targets.push((row, Hit::Paper(j as u32)));
                    }
                }
            }
        }
    }

    fn inspector(
        &mut self,
        s: &mut Scene,
        c: &mut Canvas,
        rails: &mut Canvas,
        accents: &mut Scene,
    ) {
        let r = self.layout.panel;
        panel(s, r, 38.);
        rails.fill(r, 37., Ink(0x071629, 0.18));
        let x = r.x + 28.;
        let y = r.y;
        let width = r.width - 56.;
        c.text("Материал", [x, y + 40.], 25., WHITE, true, 0.);
        icon(c, "reset", x + width - 10., y + 41., 23., SOFT);
        self.targets
            .push((box_at(x + width - 10., y + 41., 46., 46.), Hit::Reset));
        let row = b(x, y + 77., width, 46.);
        rails.fill(row, 23., Ink(0x000b1d, 0.38));
        let amt = self.mode.value;
        let stretch = self.mode.velocity.abs().min(7.) * 2.4;
        let selected = box_at(
            x + width * 0.25 + amt * (width / 2.),
            row.y + 23.,
            width / 2. - 5. + stretch,
            40. - stretch * 0.12,
        );
        rails.fill(selected, 20., Ink(0xb4e3ff, 0.16));
        if self.layered {
            accent(accents, selected, 8.);
        }
        for (i, label) in ["Прозрачный", "Матовый"].iter().enumerate() {
            let cx = x + width * (0.25 + i as f32 * 0.5);
            c.text(
                label,
                [cx, row.y + 22.],
                16.,
                if self.profile.frosted == (i == 1) {
                    WHITE
                } else {
                    SOFT
                },
                true,
                0.5,
            );
            self.targets
                .push((box_at(cx, row.y + 23., width / 2., 46.), Hit::Mode(i == 1)));
        }
        if self.focus == Some(0) {
            c.outline(row, 23., 2., MINT);
        }
        let (first, spacing) = if self.reference_layout {
            (159., 69.)
        } else {
            let button = b(x, y + 137., width, 42.);
            let (key, key_width) = if self.pad { ("Menu", 54.) } else { ("V", 28.) };
            let cap = b(x + width - key_width - 10., button.y + 8., key_width, 26.);
            let label = match self.optical_model {
                OpticalModel::Enhanced => "Улучшенная",
                OpticalModel::Classic => "Классика 0.3.0",
            };
            let baseline = button.center().y - 1.;
            c.fill(button, 21., Ink(0x000b1d, 0.32));
            c.outline(button, 21., 1., Ink(MINT.0, 0.24));
            c.text("Оптика", [x + 16., baseline], 17., WHITE, true, 0.);
            c.text(label, [cap.x - 12., baseline], 16., MINT, true, 1.);
            c.fill(cap, 9., Ink(SOFT.0, 0.14));
            c.text(key, [cap.center().x, baseline], 15., WHITE, true, 0.5);
            self.targets.push((button, Hit::Optics));
            (202., 59.)
        };
        let values = self.values();
        for (i, name) in ["Преломление", "Глубина", "Размытие", "Дисперсия", "Блик"]
            .iter()
            .enumerate()
        {
            let y = y + first + spacing * i as f32;
            let v = values[i];
            let value = match i {
                1 => format!("{:.0} pt", self.profile.depth),
                2 => format!("{:.1} pt", self.profile.frost),
                _ => format!("{:.0} %", v * 100.),
            };
            let focus = self.focus == Some(i + 1);
            c.text(
                name,
                [x, y],
                17.,
                if focus { MINT } else { WHITE },
                true,
                0.,
            );
            c.text(&value, [x + width, y], 16., MINT, true, 1.);
            let yy = y + 25.;
            let thumb = x + v * width;
            rails.fill(b(x, yy - 2.5, width, 5.), 2.5, Ink(0xcce1fd, 0.24));
            if v > 0. {
                rails.fill(b(x, yy - 2.5, width * v, 5.), 2.5, MINT);
            }
            let radius = 11. + 2.8 * self.grip[i].value;
            let thumb_rect = box_at(thumb, yy, 2.88 * radius, 2.04 * radius);
            if self.layered {
                accent(accents, thumb_rect, 7.);
            } else {
                c.thumb(thumb_rect, MINT);
            }
            self.targets
                .push((b(x - 13., yy - 17., width + 26., 36.), Hit::Slider(i)));
        }
        let save = b(x, y + 495., width, 50.);
        c.fill(save, 25., if self.focus == Some(6) { WHITE } else { MINT });
        icon(c, "save", save.x + 46., save.y + 25., 20., DARK);
        c.text(
            "Сохранить профиль",
            [save.center().x + 14., save.y + 24.],
            17.,
            DARK,
            true,
            0.5,
        );
        self.targets.push((save, Hit::Save));
    }
}

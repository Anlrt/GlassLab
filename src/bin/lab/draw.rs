use super::model::{Hit, Lab};
use glass_lab::{
    optics::{Appearance, Glass, GlassRole, Material, Rect, Scene, Shape, Vec2},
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
    let (shape, material) = if r.height > 100. {
        (Shape::Continuous(radius), Material::panel())
    } else {
        (Shape::Rounded(radius), Material::regular())
    };
    scene.add(Glass::new(r).shape(shape).material(material));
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
        "layers" => {
            path(
                c,
                &[[-10., -4.], [0., -9.], [10., -4.], [0., 1.], [-10., -4.]],
            );
            for y in [0., 4.] {
                path(c, &[[-10., y], [0., y + 5.], [10., y]]);
            }
        }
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
        self.sync_editor();
        self.targets.clear();
        let show = self.active == super::showcase::INDEX;
        let extended = show || self.extended_nav;
        let mut f = if show {
            self.composition().into_drawing()
        } else {
            let mut frame = Drawing::new(l.size, l.scale, self.backdrop);
            frame.set_appearance(self.appearance);
            frame
        };
        f.scene.set_light_angle(self.light.value);
        f.accents.set_light_angle(self.light.value);
        if self.active < 4 {
            self.sample(&mut f);
        }
        // Keep the original framing of the four reference captures.
        let full_nav = !self.reference_layout || self.active == 4;
        let (s, c) = (&mut f.scene, &mut f.ink);
        if !self.hidden {
            // These captions sit on the wallpaper itself, which can even be
            // a user's all-white photograph. Protect only their local area.
            if self.appearance.increase_contrast {
                let backing = Ink(0x071426, 1.);
                c.fill(b(28., 31., 216., 56.), 28., backing);
                c.fill(b(220., h - 87., w - 252., 50.), 25., backing);
            }
            icon(c, "brand", 62., 59., 44., MINT);
            c.text("Glass Lab", [96., 57.], 29., WHITE, true, 0.);
            let cx = w * 0.5;
            let track = self.tab_track();
            let count = track.count;
            let span = track.span();
            let bar = box_at(cx, 59., 12. + span * count as f32, 62.);
            panel(s, bar, 31.);
            let tab = track.paint(
                self.tab(),
                &mut f.underlay,
                Ink(0x74dcea, 0.20),
                self.layered,
            );
            if self.layered {
                f.accents.add(tab);
            }
            // Refract a single run of ink. The accent follows the actual
            // contour even when it cuts through a glyph or a stroke.
            f.underlay.tint_through(&tab, MINT, |rail| {
                for (i, (glyph, label, offset)) in
                    super::inspector::TABS.into_iter().take(count).enumerate()
                {
                    let x = track.center(i as f32);
                    let start = x - offset;
                    icon(rail, glyph, start, 59., 21., MUTED);
                    rail.text(label, [start + 19., 58.], 18., MUTED, true, 0.);
                    self.targets.push((box_at(x, 59., span, 55.), Hit::Tab(i)));
                }
            });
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
            if !show {
                self.inspector(s, c, &mut f.underlay, &mut f.accents);
            }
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
            } else if show {
                "← →  Положение      ↑ ↓  Палитра      L  Стекло"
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
        } else if let Some(top) = f.layers.last_mut() {
            &mut top.ink
        } else {
            &mut f.ink
        };
        if self.help {
            c.fill(b(0., 0., w, h), 0., Ink(0x000618, 0.69));
            let x = w / 2. - 277.;
            let historical = self.reference_layout && self.appearance == Appearance::default();
            let height = if historical { 506. } else { 572. };
            let y = (h - height) * 0.5;
            let opacity = if self.appearance.reduce_transparency {
                1.
            } else {
                0.98
            };
            c.fill(b(x, y, 554., height), 38., Ink(0x101f38, opacity));
            c.text("Управление", [x + 38., y + 44.], 29., WHITE, true, 0.);
            icon(c, "close", x + 503., y + 45., 25., SOFT);
            let shortcuts = [
                (
                    if extended {
                        "1  /  2  /  3  /  4  /  5  /  6"
                    } else if full_nav {
                        "1  /  2  /  3  /  4  /  5"
                    } else {
                        "1  /  2  /  3  /  4"
                    },
                    "Сменить сцену",
                ),
                (
                    "Enter  /  A",
                    if show {
                        "Сменить палитру"
                    } else if full_nav {
                        "Тумблер или микшер"
                    } else {
                        "Переключить тумблер"
                    },
                ),
                ("Пробел", "Анимация"),
                ("P  /  R3", "Пауза или продолжение"),
                ("Точка  /  L3", "Шаг на 1/60 секунды"),
                if show {
                    ("← →  /  ↑ ↓", "Положение  /  палитра")
                } else {
                    ("M  /  F", "Материал  /  фон")
                },
                ("L  /  View, Create", "Стекло на элементах управления"),
                ("Tab  /  F11", "Скрыть панели  /  полный экран"),
                ("S  /  R", "Сохранить профиль  /  сбросить"),
                ("Перетащить в окно", "PNG, JPEG или профиль JSON"),
                ("LB  /  RB, стик", "Сменить сцену, двигать линзу"),
                ("Крестовина", "Выбор и настройка параметра"),
                ("A  /  B", "Действие  /  назад"),
                ("X  /  Y", "Сброс  /  анимация"),
                ("V  /  Start, Menu", "Сравнить оптику с версией 0.3.0"),
                (
                    "C",
                    if self.appearance.increase_contrast {
                        "Контрастность повышенная"
                    } else {
                        "Контрастность обычная"
                    },
                ),
                (
                    "T",
                    if self.appearance.reduce_transparency {
                        "Прозрачность уменьшенная"
                    } else {
                        "Прозрачность обычная"
                    },
                ),
            ];
            // The archived help view ends before the three newest shortcuts.
            let count = shortcuts.len() - if historical { 3 } else { 0 };
            let step = (height - 116.) / count as f32;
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
                Ink(
                    0x08182b,
                    if self.appearance.reduce_transparency {
                        1.
                    } else {
                        0.93
                    },
                ),
            );
            c.text(&self.toast, [w / 2., h - 118.], 16., MINT, true, 0.5);
        }
        f.finish()
    }

    fn sample(&mut self, f: &mut Drawing) {
        let c = &mut f.ink;
        let l = self.layout;
        let p = self.position() + self.fluid.offset();
        // A single contour survives every tab change, including mid-flight reversals.
        let morph = self.morph.value.clamp(0., 1.);
        let slide = self.switch_mix.value.clamp(0., 1.);
        // The entire track is ordinary vector ink. Glass samples its real colors
        // after it has been painted, including the two state symbols.
        let track = l.track();
        let s = if slide > 0.001 {
            self.switch
                .paint_track(&mut f.underlay, track, slide * slide);
            &mut f.accents
        } else {
            &mut f.scene
        };
        let k = self.menu.progress();
        let merge = self.merge.value.max(0.);
        let d = self.fluid.diameter(merge, p - l.center);
        let menu = self.menu_shape().rect;
        let thumb = self.switch.thumb_rect(track);
        let u = (p + menu.center() * morph).lerp(thumb.center(), slide);
        let mix = |from: f32, to: f32| from + (to - from) * morph;
        let width = mix(d, menu.width) * (1. - slide) + thumb.width * slide;
        let height = mix(d, menu.height) * (1. - slide) + thumb.height * slide;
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
        let mut surface = self.surface(r).material(base).container(cluster);
        if slide > 0.5 {
            surface = surface.role(GlassRole::Handle);
        }
        s.add(surface);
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
            self.draw_menu(f, &surface, morph, slide);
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
        panel(s, r, 54.);
        let x = r.x + 28.;
        let y = r.y;
        let width = r.width - 56.;
        c.text("Материал", [x, y + 40.], 25., WHITE, true, 0.);
        let reset = self.layout.reset_bounds();
        let face = self.editor.button(Hit::Reset).visual_rect(reset);
        icon(
            c,
            "reset",
            face.center().x,
            face.center().y,
            face.height * 0.5,
            if self.editor.button(Hit::Reset).hovered() {
                WHITE
            } else {
                SOFT
            },
        );
        self.targets.push((reset, Hit::Reset));
        let track = self.mode_track();
        let row = track.rect;
        let contrast = self.appearance.increase_contrast;
        let rail_alpha = if self.appearance.reduce_transparency || contrast {
            1.
        } else {
            0.38
        };
        rails.fill(row, 23., Ink(0x000b1d, rail_alpha));
        let selected = track.paint(self.mode(), rails, Ink(0xb4e3ff, 0.18), self.layered);
        if self.layered {
            accents.add(selected);
        }
        rails.tint_through(&selected, MINT, |rails| {
            for (i, label) in super::inspector::MODES.iter().enumerate() {
                let cx = track.center(i as f32);
                rails.text(label, [cx, row.y + 22.], 16., MUTED, true, 0.5);
                self.targets
                    .push((box_at(cx, row.y + 23., width / 2., 46.), Hit::Mode(i == 1)));
            }
        });
        let show_focus = self.pad_focus || self.key_focus;
        if show_focus && self.focus == Some(0) {
            c.outline(row, 23., 2., MINT);
        }
        if !self.reference_layout {
            let button = b(x, y + 137., width, 42.);
            let (key, key_width) = if self.pad { ("Menu", 54.) } else { ("V", 28.) };
            let cap = b(x + width - key_width - 10., button.y + 8., key_width, 26.);
            let label = match self.optical_model {
                OpticalModel::Enhanced => "Улучшенная",
                OpticalModel::Projected => "Проекция",
                OpticalModel::Classic => "Классика 0.3.0",
                #[cfg(feature = "study-optics")]
                OpticalModel::Study => "Студия",
            };
            let baseline = button.center().y - 1.;
            c.fill(button, 21., Ink(0x000b1d, 0.32));
            c.outline(
                button,
                21.,
                1.,
                Ink(MINT.0, if contrast { 0.75 } else { 0.24 }),
            );
            c.text("Оптика", [x + 16., baseline], 17., WHITE, true, 0.);
            c.text(label, [cap.x - 12., baseline], 16., MINT, true, 1.);
            c.fill(cap, 9., Ink(SOFT.0, 0.14));
            c.text(key, [cap.center().x, baseline], 15., WHITE, true, 0.5);
            self.targets.push((button, Hit::Optics));
        }
        let material = self.material();
        let values = Self::slider_values(material);
        for (i, name) in ["Преломление", "Глубина", "Размытие", "Дисперсия", "Блик"]
            .iter()
            .enumerate()
        {
            let rail = self.material_rail(i);
            let yy = rail.center().y;
            let y = yy - 25.;
            let v = values[i];
            let value = match i {
                1 => format!("{:.0} pt", material.depth),
                2 => format!("{:.1} pt", material.frost),
                _ => format!("{:.0} %", v * 100.),
            };
            let focus = show_focus && self.focus == Some(i + 1);
            c.text(
                name,
                [x, y],
                17.,
                if focus { MINT } else { WHITE },
                true,
                0.,
            );
            c.text(&value, [x + width, y], 16., MINT, true, 1.);
            rails.fill(rail, 2.5, Ink(0xcce1fd, if contrast { 0.40 } else { 0.24 }));
            if v > 0. {
                rails.fill(
                    Rect {
                        width: rail.width * v,
                        ..rail
                    },
                    2.5,
                    MINT,
                );
            }
            let thumb_rect = self.material_thumb(i, rail, v);
            c.fill(thumb_rect, thumb_rect.height * 0.5, WHITE);
            if contrast {
                c.outline(thumb_rect, thumb_rect.height * 0.5, 2., DARK);
                if focus {
                    c.outline(
                        b(
                            thumb_rect.x - 3.,
                            thumb_rect.y - 3.,
                            thumb_rect.width + 6.,
                            thumb_rect.height + 6.,
                        ),
                        thumb_rect.height * 0.5 + 3.,
                        2.,
                        MINT,
                    );
                }
            }
            self.targets
                .push((b(x - 13., yy - 17., width + 26., 36.), Hit::Slider(i)));
        }
        let save = self.layout.save_bounds();
        let face = self.editor.button(Hit::Save).visual_rect(save);
        let scale = face.height / save.height;
        c.fill(
            face,
            face.height * 0.5,
            if show_focus && self.focus == Some(6) {
                WHITE
            } else if self.editor.button(Hit::Save).hovered() {
                Ink(0xb4fff3, 1.)
            } else {
                MINT
            },
        );
        icon(
            c,
            "save",
            face.x + 46. * scale,
            face.center().y,
            20. * scale,
            DARK,
        );
        c.text(
            "Сохранить профиль",
            [face.center().x + 14. * scale, face.y + 24. * scale],
            17. * scale,
            DARK,
            true,
            0.5,
        );
        self.targets.push((save, Hit::Save));
    }
}

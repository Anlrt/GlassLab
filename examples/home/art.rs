//! Vector fallback art and optional host-supplied textures share the same layout.
use super::*;
use std::borrow::Cow;
use std::f32::consts::{PI, TAU};

const WHITE: u32 = 0xf5faff;
const MUTE: u32 = 0xb9cbe3;
pub(super) const COVERS: [(&str, &str, u32, u32, u32); 10] = [
    (
        "Orbital",
        "Космическое путешествие",
        0x12334c,
        0x217ea6,
        0x99ffed,
    ),
    ("Ember", "Приключение", 0x55213e, 0xd35854, 0xffd18c),
    ("Violet Drift", "Гонки", 0x2a215f, 0x6853dd, 0xf2abff),
    ("Solstice", "Исследование", 0x073f46, 0x118672, 0xcbffad),
    ("Frequency", "Музыка", 0x223669, 0x3569dd, 0x92e5ff),
    ("Parallax", "Головоломка", 0x55203a, 0xd93d84, 0xffb49e),
    ("Zenith", "Стратегия", 0x1b2b5b, 0x3965a8, 0xc0d5ff),
    ("Supernova", "Аркада", 0x47263c, 0xbb673a, 0xffec72),
    ("Archipelago", "Симулятор", 0x153961, 0x236fb8, 0x98f6fc),
    ("Undertow", "Саундтрек", 0x283265, 0x8859c0, 0xfdc7ff),
];
pub(super) fn title(id: usize) -> Cow<'static, str> {
    let s = COVERS[id % COVERS.len()].0;
    if id < COVERS.len() {
        Cow::Borrowed(s)
    } else {
        Cow::Owned(format!("{s}  {:02}", 1 + id / COVERS.len()))
    }
}
fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |shift: u32| {
        let x = ((a >> shift) & 255) as f32;
        let y = ((b >> shift) & 255) as f32;
        ((x + (y - x) * t.clamp(0., 1.)) as u32) << shift
    };
    ch(16) | ch(8) | ch(0)
}
fn orbit(
    c: &mut Canvas,
    center: Vec2,
    axes: Vec2,
    angle: f32,
    color: Ink,
    width: f32,
    range: (f32, f32),
) {
    let axis = Vec2::from_angle(angle);
    let at = |t: f32| center + axis.rotate(Vec2::from_angle(t) * axes);
    let segments = ((range.1 - range.0) * axes.x / 11.).clamp(18., 100.) as usize;
    let mut p = at(range.0);
    for i in 1..=segments {
        let q = at(range.0 + (range.1 - range.0) * i as f32 / segments as f32);
        c.line(p.to_array(), q.to_array(), width, color);
        p = q;
    }
}
fn planet(c: &mut Canvas, pos: Vec2, r: f32, palette: [u32; 3], large: bool) {
    let [base, mid, high] = palette;
    let layer = |t: f32| {
        if t < 0.24 {
            mix(high, mid, (t / 0.24).sqrt())
        } else {
            mix(mid, base, ((t - 0.24) / 0.76).sqrt())
        }
    };
    let axis = Vec2::new(1.86, 0.28) * r;
    let angle = -0.31;
    if large {
        for (mul, a) in [(2.48, 0.19), (2.28, 0.26), (1.54, 0.26)] {
            orbit(
                c,
                pos,
                Vec2::new(mul, 0.75) * r,
                angle,
                Ink(high, a),
                1.,
                (0., TAU),
            );
        }
        for i in 0..15 {
            c.dot(pos.x, pos.y, r + 2. + i as f32 * 2.7, Ink(mid, 0.034));
        }
    }
    orbit(c, pos, axis, angle, Ink(high, 0.66), r * 0.05, (PI, TAU));
    let n = if large { 75 } else { 14 };
    for i in 0..=n {
        let f = i as f32 / n as f32;
        let radius = r * (1. - 0.51 * f);
        c.dot(
            pos.x + r * f * 0.27,
            pos.y + r * f * 0.39,
            radius,
            Ink(layer(f), 1.),
        );
    }
    orbit(c, pos, axis, angle, Ink(high, 0.98), r * 0.05, (0., PI));
    if large {
        orbit(c, pos, axis * 1.10, angle, Ink(high, 0.65), 1.4, (0., TAU));
        orbit(
            c,
            pos,
            axis * 0.93,
            angle,
            Ink(high, 0.54),
            1.4,
            (0.2, PI - 0.25),
        );
        let p = pos + Vec2::new(1.67, -1.13) * r;
        c.dot(p.x, p.y, r * 0.16, Ink(high, 1.));
        c.dot(p.x + 2., p.y + 3., r * 0.148, Ink(base, 1.));
        let p = pos + Vec2::new(-1.68, 0.86) * r;
        c.dot(p.x, p.y, r * 0.045, Ink(high, 1.));
    }
}
fn cover(
    c: &mut Canvas,
    rect: Rect,
    (id, texture): (usize, Option<&glass_lab::view::Cover>),
    focus: f32,
    favorite: bool,
    hover: bool,
    contrast: bool,
) {
    let (_, _, base, mid, high) = COVERS[id % COVERS.len()];
    let inset = 14. - focus * 7.;
    let r = Rect::centered(
        rect.center(),
        Vec2::new(rect.width, rect.height) - Vec2::splat(inset * 2.),
    );
    let radius = 36.;
    c.fill_shape(r, Shape::Continuous(radius), Ink(base, 1.));
    let h = r.height - 46.;
    if let Some(texture) = texture {
        c.cover(
            Rect::new(r.x + 5., r.y + 5., r.width - 10., h - 4.),
            radius - 5.,
            texture,
            1.,
        );
    } else {
        let center = Vec2::new(r.center().x, r.y + h * 0.5 + 3.);
        let size = (h * 0.32).min(r.width * 0.195);
        // Keep every cover within the same rounded allocation at every zoom.
        for i in 0..9 {
            let k = i as f32 / 9.;
            let pad = 0.5 + k * 5.;
            c.fill_shape(
                Rect::new(
                    r.x + pad,
                    r.y + pad,
                    r.width - 2. * pad,
                    r.height - pad * (2. + k * 3.),
                ),
                Shape::Continuous(radius - pad),
                Ink(mid, if contrast { 0.022 } else { 0.052 }),
            );
        }
        for i in 0..11 {
            let p = ((459 * i + 233 * id) % 991) as f32 / 991.;
            let q = ((373 * i + 241 * id) % 311) as f32 / 311.;
            c.dot(
                r.x + 14. + (r.width - 28.) * p,
                r.y + 18. + (h - 34.) * q,
                if i % 3 == 0 { 1.45 } else { 0.88 },
                Ink(high, 0.7),
            );
        }
        let at = |x: f32, y: f32| (center + Vec2::new(x, y) * size).to_array();
        match id % 5 {
            0 => planet(c, center, size, [base, mid, high], false),
            1 => {
                c.dot(center.x, center.y, size * 1.11, Ink(high, 1.));
                for i in 0..7 {
                    let y = -0.02 + i as f32 * 0.17;
                    c.line(
                        at(-1.15, y),
                        at(1.15, y),
                        size * (0.035 + 0.016 * i as f32),
                        Ink(mid, 1.),
                    );
                }
                for i in 0..3 {
                    let x = i as f32 * 0.18;
                    c.line(
                        at(-1.55 + x, 0.86),
                        at(-0.74 + x, 0.17),
                        size * 0.19,
                        Ink(base, 1.),
                    );
                    c.line(
                        at(-0.74 + x, 0.17),
                        at(-0.05 + x, 0.86),
                        size * 0.19,
                        Ink(base, 1.),
                    );
                }
            }
            2 => {
                for i in 0..7 {
                    let t = i as f32 / 6.;
                    let a = at(-0.9 + t * 1.8 - 0.48, 0.96);
                    let b = at(-0.9 + t * 1.8 + 0.48, -0.96);
                    c.line(a, b, size * 0.16, Ink(mix(mid, high, t), 1.));
                }
            }
            3 => {
                for i in 0..4 {
                    let f = i as f32 * 0.22;
                    let k = Ink(mix(high, mid, f), 0.97);
                    c.line(at(-1.16 + f, 0.9), at(0., -1.11 + f * 1.7), size * 0.11, k);
                    c.line(at(0., -1.11 + f * 1.7), at(1.16 - f, 0.9), size * 0.11, k);
                }
                c.dot(
                    center.x + size * 0.87,
                    center.y - size * 0.83,
                    size * 0.33,
                    Ink(high, 1.),
                );
            }
            _ => {
                for i in 0..15 {
                    let t = i as f32;
                    let h = 0.10 + ((t * 0.81).sin() * 0.32 + 0.76) * (t / 14. * PI).sin();
                    let x = (t - 7.) * 0.19;
                    c.line(at(x, -h), at(x, h), size * 0.105, Ink(high, 1.));
                }
            }
        }
    }
    if hover {
        c.fill_shape(r, Shape::Continuous(radius), Ink(WHITE, 0.06));
    }
    c.text(
        &title(id),
        [r.x + 18., r.y + r.height - 26.],
        19.,
        Ink(WHITE, 1.),
        true,
        0.,
    );
    if favorite {
        let p = Vec2::new(r.x + r.width - 23., r.y + 23.);
        for j in 0..5 {
            let a = p + Vec2::from_angle(j as f32 * TAU / 5. - PI * 0.5) * 7.1;
            let b = p + Vec2::from_angle((j + 2) as f32 * TAU / 5. - PI * 0.5) * 7.1;
            c.line(
                a.to_array(),
                b.to_array(),
                if contrast { 2.2 } else { 1.7 },
                Ink(high, 1.),
            );
        }
    }
    if focus > 0.01 {
        let ring = Rect::new(r.x - 4., r.y - 4., r.width + 8., r.height + 8.);
        let shape = Shape::Continuous(radius + 4.);
        if contrast {
            // A dark outer keyline keeps focus visible over bright wallpaper.
            c.outline_shape(ring, shape, 7., Ink(0x02091b, focus.min(1.)));
        }
        c.outline_shape(
            ring,
            shape,
            if contrast { 4. } else { 2.5 },
            Ink(ACCENT, focus.min(1.)),
        );
    }
}
fn brand(c: &mut Canvas, r: Rect) {
    let center = Vec2::new(r.x + 24., r.y + 59.);
    c.dot(center.x, center.y, 7., Ink(ACCENT, 1.));
    for (a, start) in [(12., 0.9), (18., -1.8)] {
        orbit(
            c,
            center,
            Vec2::splat(a),
            0.,
            Ink(ACCENT, 1.),
            3.,
            (start, start + PI * 1.57),
        );
    }
    c.text(
        "Glass Home",
        [r.x + 57., r.y + 58.],
        24.,
        Ink(WHITE, 1.),
        true,
        0.,
    );
}
struct Info {
    appearance: Appearance,
    id: usize,
    count: usize,
    library: bool,
    filtered: bool,
    reduced: bool,
    phase: f32,
    controller: bool,
}
fn pad_hints(c: &mut Canvas, x: f32, y: f32, library: bool, secondary: Ink) {
    for (offset, slot, label) in [
        (0., 1, "Выбрать"),
        (
            130.,
            3,
            if library {
                "Главная"
            } else {
                "Библиотека"
            },
        ),
        (294., 2, "Звук"),
        (390., 0, if library { "Назад" } else { "Выход" }),
    ] {
        let px = x + offset + 11.;
        for j in 0..4 {
            let v = Vec2::from_angle(j as f32 * PI * 0.5) * 8.5;
            let (r, ink) = if j == slot {
                (4.5, Ink(ACCENT, 1.))
            } else {
                (3.1, Ink(secondary.0, 0.65))
            };
            c.dot(px + v.x, y + v.y, r, ink);
        }
        c.text(label, [px + 24., y], 17., secondary, true, 0.);
    }
    if library {
        c.text("View   Фильтр", [x + 504., y], 17., secondary, true, 0.);
    }
}
fn scene(c: &mut Canvas, home: &Info, frame: Rect, screen: Rect) {
    let id = home.id;
    let (_, genre, base, mid, high) = COVERS[id % COVERS.len()];
    let y = frame.y + 0.5 * (frame.height - 810.);
    let x = frame.x + 6.;
    let contrast = home.appearance.increase_contrast;
    let secondary = Ink(if contrast { WHITE } else { MUTE }, 1.);
    let dim = if contrast {
        0.45 + 0.22 * home.phase
    } else {
        0.18 + 0.34 * home.phase
    };
    c.fill(screen, 0., Ink(0x02091b, dim));
    brand(c, frame);
    if !home.library {
        for i in 0..95 {
            let fx = ((i * 79 + 142) % 227) as f32 / 227.;
            let fy = ((i * 53 + 23) % 191) as f32 / 191.;
            c.dot(
                frame.x + frame.width * fx,
                y + 116. + 307. * fy,
                if i % 7 == 0 { 1.7 } else { 0.85 },
                Ink(high, 0.10 + fx * 0.56),
            );
        }
        let pos = Vec2::new(frame.x + frame.width * 0.738, y + 266.);
        planet(
            c,
            pos,
            (frame.width * 0.106).min(137.),
            [mix(base, 0x040a24, 0.64), mid, high],
            true,
        );
        c.text(
            "В ЦЕНТРЕ ВНИМАНИЯ",
            [x, y + 168.],
            15.,
            Ink(high, 1.),
            true,
            0.,
        );
        c.text(
            &title(id),
            [x - 3., y + 236.],
            76.,
            Ink(WHITE, 1.),
            true,
            0.,
        );
        c.text(
            genre,
            [x, y + 304.],
            24.,
            Ink(WHITE, if contrast { 1. } else { 0.86 }),
            false,
            0.,
        );
        c.text(
            "Недавние",
            [x, frame.y + frame.height - 334.],
            28.,
            Ink(WHITE, 1.),
            true,
            0.,
        );
        c.text(
            &format!("{:02}   /   {:02}", id + 1, home.count),
            [frame.x + frame.width - 6., frame.y + frame.height - 334.],
            17.,
            secondary,
            true,
            1.,
        );
    } else {
        let count = home.count;
        let label = if home.filtered {
            "Избранное"
        } else {
            "Библиотека"
        };
        c.text(
            &format!("{label}   ·   {count}"),
            [x, frame.y + 145.],
            36.,
            Ink(WHITE, 1.),
            true,
            0.,
        );
        if count == 0 {
            c.text(
                "Здесь пока пусто",
                frame.center().to_array(),
                30.,
                Ink(WHITE, 1.),
                true,
                0.5,
            );
            c.text(
                "Откройте все карточки и добавьте одну в избранное.",
                [frame.center().x, frame.center().y + 47.],
                18.,
                secondary,
                false,
                0.5,
            );
        }
    }
    let bottom = frame.y + frame.height - 41.;
    let right = frame.x + frame.width - 6.;
    if home.controller {
        pad_hints(c, x, bottom, home.library, secondary);
        let style = match (contrast, home.appearance.reduce_transparency) {
            (false, false) => "L3   Стекло",
            (true, false) => "L3   Контраст",
            (true, true) => "L3   Фон + контраст",
            (false, true) => "L3   Плотный фон",
        };
        c.text(style, [right - 6., bottom], 16., secondary, true, 1.);
        c.text(
            if home.reduced {
                "Меню   Без анимаций"
            } else {
                "Меню   Анимации"
            },
            [right - 174., bottom],
            16.,
            secondary,
            false,
            1.,
        );
    } else {
        c.text(
            if home.library {
                "Enter   Выбрать       F   Фильтр       A   Звук       Esc   Назад"
            } else {
                "Enter   Выбрать       L   Библиотека       A   Звук"
            },
            [x, bottom],
            17.,
            secondary,
            true,
            0.,
        );
        // Fixed anchors leave room for every state at the minimum logical width.
        // The labels themselves indicate state even without colour cues.
        for (offset, active, off, on) in [
            (305., contrast, "C   Контраст", "C   Высокий контраст"),
            (
                154.,
                home.appearance.reduce_transparency,
                "T   Стекло",
                "T   Плотный фон",
            ),
            (0., home.reduced, "R   Анимации", "R   Без анимаций"),
        ] {
            c.text(
                if active { on } else { off },
                [right - offset, bottom],
                16.,
                if active { Ink(ACCENT, 1.) } else { secondary },
                active,
                1.,
            );
        }
    }
}

impl Home {
    pub(super) fn draw(&mut self) -> &Drawing {
        self.draw_with(None)
    }
    pub(super) fn draw_with(&mut self, covers: Option<&glass_lab::view::CoverCache>) -> &Drawing {
        let artwork = &self.artwork;
        let frame = self.frame();
        let screen = self.screen();
        let info = Info {
            appearance: self.graphics.appearance,
            id: self.selected().unwrap_or(0),
            count: self.active().list.len(),
            library: self.library,
            filtered: self.filtered,
            reduced: self.reduced,
            phase: self.page.opacity(),
            controller: self.controller,
        };
        let panel = self
            .overlay()
            .map(|o| (o, self.overlay_bounds(), self.overlay_target()));
        let hovered = self.scroll_point.and_then(|p| self.active().list.hit(p));
        let shelf = &self.shelves[usize::from(self.library)];
        let favorites = &self.favorites;
        let viewport = self.viewport();
        self.canvas.reset(viewport.pixels(), viewport.scale());
        self.canvas.set_appearance(info.appearance);
        self.canvas.set_backdrop(4);
        let controls_visible = self.controls_visible();
        let was_favorite = self.was_favorite;
        let mut root = self.canvas.root();
        // Paint the navigation rail directly on the backdrop. Other artwork
        // and the two labels follow, then the moving lens shares one optical
        // pass with the independent buttons.
        let pages = self.header.bounds(Action::Pages).unwrap();
        root.glass(Glass::new(pages).material(Material::regular()));
        root.content(|c| {
            scene(c, &info, frame, screen);
            self.drawn = shelf.cells.paint(&shelf.list, c, |c, id, r, motion| {
                cover(
                    c,
                    r,
                    (
                        id,
                        covers.and_then(|cache| cache.get(id as u64, artwork.revision(id))),
                    ),
                    motion.value,
                    favorites[id],
                    hovered == Some(id) && panel.is_none(),
                    info.appearance.increase_contrast,
                )
            });
            if info.library && shelf.list.max_offset() > 0. {
                let v = shelf.list.viewport();
                let height = (v.height * v.height / (v.height + shelf.list.max_offset())).max(32.);
                let y = v.y + (v.height - height) * (shelf.list.offset() / shelf.list.max_offset());
                c.fill(
                    Rect::new(v.x + v.width + 12., v.y, 4., v.height),
                    2.,
                    Ink(
                        MUTE,
                        if info.appearance.increase_contrast {
                            0.44
                        } else {
                            0.18
                        },
                    ),
                );
                c.fill(
                    Rect::new(v.x + v.width + 12., y, 4., height),
                    2.,
                    Ink(
                        ACCENT,
                        if info.appearance.increase_contrast {
                            1.
                        } else {
                            0.83
                        },
                    ),
                );
            }
        });
        self.header.paint(&mut root);
        if let Some((overlay, bounds, target)) = panel {
            let opacity = self.slide.opacity();
            let secondary = Ink(
                if info.appearance.increase_contrast {
                    WHITE
                } else {
                    MUTE
                },
                opacity,
            );
            root.content(|c| c.fill(screen, 0., Ink(0x020617, opacity * 0.47)));
            let mat = Material::panel();
            // Content and its controls move together. The near-rest geometry is
            // also used to map incoming absolute pointer events into the panel.
            root.glass(
                Glass::new(bounds)
                    .shape(Shape::Continuous(59.))
                    .material(mat),
            );
            let offset = bounds.center() - 0.5 * Vec2::new(target.width, target.height);
            let popup = &self.popup;
            root.group(offset, |g| {
                g.content(|c| {
                    let local = Rect::new(
                        bounds.x - offset.x,
                        bounds.y - offset.y,
                        bounds.width,
                        bounds.height,
                    );
                    c.clipped(local, |c| match overlay {
                        Overlay::Details(id) => {
                            c.text(
                                "ИЗБРАННОЕ",
                                [281., 54.],
                                15.,
                                Ink(ACCENT, opacity),
                                true,
                                0.5,
                            );
                            c.text(
                                &title(id),
                                [281., 101.],
                                35.,
                                Ink(WHITE, opacity),
                                true,
                                0.5,
                            );
                            c.text(
                                if was_favorite {
                                    "Убрать карточку из избранного?"
                                } else {
                                    "Добавить карточку в избранное?"
                                },
                                [281., 149.],
                                20.,
                                secondary,
                                false,
                                0.5,
                            );
                        }
                        Overlay::Quit => {
                            c.text(
                                "GLASS HOME",
                                [281., 54.],
                                15.,
                                Ink(ACCENT, opacity),
                                true,
                                0.5,
                            );
                            c.text(
                                "Закрыть приложение?",
                                [281., 101.],
                                34.,
                                Ink(WHITE, opacity),
                                true,
                                0.5,
                            );
                            c.text(
                                "Изменения в демо не сохранятся.",
                                [281., 149.],
                                20.,
                                secondary,
                                false,
                                0.5,
                            );
                        }
                        Overlay::Audio => {
                            c.text("Звук", [42., 42.], 28., Ink(WHITE, opacity), true, 0.);
                            for (i, label) in AUDIO_ROWS.iter().enumerate() {
                                let y = 96. + 76. * i as f32;
                                let v = popup
                                    .get::<GlassSlider>(Action::Channel(i))
                                    .unwrap()
                                    .preview();
                                c.text(label, [47., y], 18., Ink(WHITE, opacity), true, 0.);
                                c.text(
                                    &format!("{:.0}%", v * 100.),
                                    [425., y],
                                    17.,
                                    Ink(ACCENT, opacity),
                                    true,
                                    1.,
                                );
                            }
                        }
                    })
                });
                if controls_visible {
                    popup.paint(g);
                }
            });
        }
        self.canvas.drawing()
    }
}

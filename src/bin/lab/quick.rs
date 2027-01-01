//! Local simulation only. All settings live with the current Lab instance.
use super::{
    draw::{MINT, WHITE, box_at, icon},
    model::{Hit, Lab, Layout},
    pad::Action,
};
use glass_lab::{
    KeyedMotion, Pose,
    controls::{Event, GlassPanel, GlassTile, Paint, Slider},
    layout::{Align, Item, Key, Layout as Flow, Length, Placed},
    optics::{Animated, Color, Glass, Material, Rect, Shape, Spring, Vec2},
    routing::{Direction, Router, Source, Target},
    ui::{Node, Phase, Ui, Value},
    view::{Canvas, Drawing, Ink},
};

const INSPECTOR: [Hit; 7] = [
    Hit::Mode(false),
    Hit::Slider(0),
    Hit::Slider(1),
    Hit::Slider(2),
    Hit::Slider(3),
    Hit::Slider(4),
    Hit::Save,
];
const COLORS: [u32; 5] = [0xffdb94, MINT.0, 0xbfb1ff, 0x7adfff, 0xffafad];
// The demo's logical width is constant. Resizing changes the panel origin
// and device scale, never the spacing between children.
const PANEL_WIDTH: f32 = 620.;
const GUTTER: f32 = 28.;
const TILE_GAP: f32 = 12.;
#[cfg(test)]
const TILE_RADIUS: f32 = 28.;
const ICON_X: f32 = 44.;
const ICON_TO_RAIL: f32 = 40.;
const PILL_HEIGHT: f32 = 82.;
const APP_PITCH: f32 = 54.;
const EXPANSION: f32 = 3. * APP_PITCH + 10.;

struct PanelLayout {
    tiles: [Placed; 3],
    brightness: Placed,
    volume: Placed,
    rails: [Placed; 5],
    disclosure: Rect,
    height: f32,
}
impl PanelLayout {
    fn new(width: f32) -> Self {
        let header = 76.;
        let gap = 14.;
        let height = header + 3. * PILL_HEIGHT + 2. * gap + GUTTER;
        let root = Placed::root(Rect::new(0., 0., width, height));
        let [tiles, brightness, volume] = Flow::column()
            .gap(gap)
            .insets(GUTTER, header, GUTTER, GUTTER)
            .place(root, ["tiles", "brightness", "volume"].map(Item::new));
        let tiles = Flow::row().gap(TILE_GAP).place(
            tiles,
            ["wifi", "bluetooth", "hdr"].map(|id| Item::new(id).optical_overflow(9.)),
        );
        let [disclosure] = Flow::overlay()
            .align(Align::End, Align::Center)
            .insets(0., 0., 14., 0.)
            .place(volume, [Item::new("disclosure").fixed(Vec2::splat(52.))]);
        let apps = Flow::column().insets(0., PILL_HEIGHT - 2., 0., 0.).place(
            volume,
            ["music", "web", "chat"].map(|id| Item::new(id).height(Length::fixed(APP_PITCH))),
        );
        let rails = [brightness, volume, apps[0], apps[1], apps[2]];
        let right = volume.rect.width - disclosure.local.x + 26.;
        let rails = std::array::from_fn(|i| {
            let app = i >= 2;
            Flow::row()
                .align(Align::Start, Align::Center)
                .insets(
                    ICON_X + ICON_TO_RAIL + if app { 24. } else { 0. },
                    0.,
                    if i == 0 { 41. } else { right },
                    0.,
                )
                .place(
                    rails[i],
                    [Item::new("rail")
                        .height(Length::fixed(if app { 7. } else { 8. }))
                        .optical_overflow(18.)],
                )[0]
        });
        Self {
            tiles,
            brightness,
            volume,
            rails,
            disclosure: disclosure.rect,
            height,
        }
    }
}
static PANEL: std::sync::LazyLock<PanelLayout> =
    std::sync::LazyLock::new(|| PanelLayout::new(PANEL_WIDTH));

fn tile_box(i: usize) -> Rect {
    PANEL.tiles[i].rect
}
fn rail_box(i: usize) -> Rect {
    PANEL.rails[i].rect
}

fn within(panel: Rect, local: Rect) -> Rect {
    Rect::new(
        panel.x + local.x,
        panel.y + local.y,
        local.width,
        local.height,
    )
}

fn knob_size(index: usize) -> Vec2 {
    if index < 2 {
        Vec2::new(36., 23.)
    } else {
        Vec2::new(29., 19.)
    }
}

// The tap target includes a small margin around the visible endpoints.
// The public control still maps 0..=1 to the actual rail.
fn level_bounds(rail: Rect) -> Rect {
    box_at(rail.center().x, rail.center().y, rail.width, 38.)
}

// Match the enclosing sheet by its layout key. Rows are removed from
// interaction on close but retained for painting until their fade finishes.
struct Mixer {
    motion: KeyedMotion<Key>,
    open: bool,
    moving: bool,
}
impl Default for Mixer {
    fn default() -> Self {
        let mut mixer = Self {
            motion: KeyedMotion::default().with_spring(Spring::new(0.47, 0.22)),
            open: false,
            moving: true,
        };
        mixer.advance(0., true);
        mixer
    }
}
impl Mixer {
    fn advance(&mut self, dt: f32, reduced: bool) -> bool {
        if !self.moving {
            return false;
        }
        let mut sheet = PANEL.volume.rect;
        if self.open {
            sheet.height += EXPANSION;
        }
        let volume = (PANEL.volume.key, Pose::new(sheet, PILL_HEIGHT * 0.5));
        let rows = PANEL.rails[2..]
            .iter()
            .take(if self.open { 3 } else { 0 })
            .map(|r| (r.key, Pose::new(r.rect, r.rect.height * 0.5)));
        self.moving = self
            .motion
            .sync(std::iter::once(volume).chain(rows), dt, reduced);
        self.moving
    }
    fn extent(&self) -> f32 {
        let sheet = self
            .motion
            .get(PANEL.volume.key)
            .expect("persistent volume sheet");
        (sheet.rect.height - PILL_HEIGHT).max(0.)
    }
}

pub struct Quick {
    pub metrics: Option<glass_lab::view::TextMetrics>,
    nav: Router<Hit>,
    ui: Ui<'static, Hit>,
    levels: [f32; 5],
    tiles: [bool; 3],
    mixer: Mixer,
    selected: Hit,
    marker: [Animated; 4],
    strength: Animated,
}
impl Default for Quick {
    fn default() -> Self {
        let at = |v| Animated::new(v, Spring::SNAPPY);
        let mut quick = Self {
            metrics: None,
            nav: Router::default(),
            ui: Ui::default(),
            levels: [0.76, 0.58, 0.82, 0.36, 0.64],
            tiles: [true, true, false],
            mixer: Mixer::default(),
            selected: Hit::Level(1),
            marker: Self::marker_target(Hit::Level(1)).map(at),
            strength: at(0.),
        };
        quick.sync();
        quick
    }
}

impl Quick {
    // Panel-local allocations are constant. Re-declare only when the mixer
    // opens or closes. Its rows stop accepting input before the fade ends.
    fn sync(&mut self) {
        let open = self.open();
        let [wifi, bluetooth, hdr] = self.tiles;
        let tiles = [
            GlassTile::new("Wi-Fi", wifi).status("Выкл.", "Home"),
            GlassTile::new("Bluetooth", bluetooth).status("Выкл.", "DualSense"),
            GlassTile::new("HDR", hdr),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, tile)| Node::new(Hit::Tile(i), tile_box(i), tile));
        let levels = self.levels.into_iter().enumerate().map(|(i, value)| {
            let rail = rail_box(i);
            let slider = Slider::new(value)
                .accent(COLORS[i])
                .thumb_size(knob_size(i))
                .track_height(rail.height);
            Node::new(Hit::Level(i), level_bounds(rail), slider).input_enabled(i < 2 || open)
        });
        self.ui.sync(tiles.chain(levels), false);
        self.commit_changes();
    }

    fn slider(&self, i: usize) -> &Slider {
        self.ui.get::<Slider>(Hit::Level(i)).expect("level")
    }

    fn tile(&self, i: usize) -> &GlassTile<'static> {
        self.ui.get::<GlassTile>(Hit::Tile(i)).expect("tile")
    }

    // Commit once to the model. The live preview belongs to the widget.
    fn commit_changes(&mut self) {
        for change in self.ui.drain() {
            match (change.phase, change.key, change.value) {
                (Phase::Commit, Hit::Level(i), Value::Number(v)) => self.levels[i] = v,
                (Phase::Commit, Hit::Tile(i), Value::Toggle(v)) => self.tiles[i] = v,
                _ => {}
            }
        }
    }

    // Lab owns optical picking and focus across the panel and inspector.
    fn action(&mut self, event: Event) {
        if matches!(self.selected, Hit::Level(i) if self.slider(i).pressed()) {
            return;
        }
        self.ui.send(self.selected, Event::Focus(true));
        self.ui.send(self.selected, event);
        self.ui.send(self.selected, Event::Focus(false));
        self.commit_changes();
    }

    pub fn reset(&mut self) {
        let metrics = self.metrics.take();
        *self = Self::default();
        self.metrics = metrics;
    }

    pub fn open(&self) -> bool {
        self.mixer.open
    }
    pub fn stick_target(&self) -> Option<f32> {
        match self.selected {
            Hit::Level(i) => Some(self.slider(i).preview()),
            Hit::Tile(i) => Some(self.tiles[i] as u8 as f32),
            _ => None,
        }
    }
    fn expand(&mut self, open: bool) {
        if self.mixer.open != open {
            self.mixer.moving = true;
            self.mixer.open = open;
            self.sync();
        }
        self.selected = if open { Hit::Level(2) } else { Hit::Mixer };
    }
    pub fn activate(&mut self, hit: Hit) {
        self.selected = hit;
        match hit {
            Hit::Tile(_) => self.action(Event::Activate),
            Hit::Mixer => self.expand(!self.open()),
            _ => {}
        }
    }
    pub fn adjust(&mut self, i: usize, value: f32) {
        if !value.is_finite() || self.slider(i).pressed() {
            return;
        }
        let value = value.clamp(0., 1.);
        if self.levels[i] != value {
            self.levels[i] = value;
            self.ui.set_value(Hit::Level(i), Value::Number(value));
        }
    }
    pub fn demo(&mut self, time: f32) {
        let t = time % 8.;
        let open = (3.0..7.0).contains(&t);
        if self.open() != open {
            self.expand(open);
        }
        let index = if open {
            2 + ((t - 3.) * 0.75) as usize
        } else {
            usize::from(t >= 1.3)
        };
        self.selected = Hit::Level(index);
        self.adjust(index, 0.52 + 0.36 * (t * 3.2).sin());
        let hdr = (1.7..5.5).contains(&t);
        if hdr != self.tiles[2] {
            self.tiles[2] = hdr;
            self.ui.set_value(Hit::Tile(2), Value::Toggle(hdr));
        }
    }
    // Panel-local centre and size. Retarget all four springs without
    // snapping when a second navigation input arrives during the first.
    fn marker_target(hit: Hit) -> [f32; 4] {
        let r = match hit {
            Hit::Tile(i) => tile_box(i),
            Hit::Level(0) => PANEL.brightness.rect,
            Hit::Level(1) => {
                let r = PANEL.volume.rect;
                return [
                    (r.x + PANEL.disclosure.x) * 0.5,
                    r.center().y,
                    PANEL.disclosure.x - r.x,
                    r.height - 4.,
                ];
            }
            Hit::Level(i) => {
                let r = PANEL.volume.rect;
                return [
                    r.center().x,
                    rail_box(i).center().y,
                    r.width - 24.,
                    APP_PITCH - 6.,
                ];
            }
            _ => {
                let r = PANEL.disclosure;
                return [r.center().x, r.center().y, r.width, r.height];
            }
        };
        [r.center().x, r.center().y, r.width + 8., r.height + 8.]
    }

    fn highlight(&self, panel: Rect) -> (Rect, Vec2) {
        let [x, y, w, h] = self.marker.map(|a| a.value);
        // The menu moves along one axis. Panel focus can stretch on either axis,
        // including both components of a diagonal jump from a tile to a rail.
        let speed = Vec2::new(
            self.marker[0].velocity / 1900.,
            self.marker[1].velocity / 1080.,
        )
        .clamp_length_max(1.);
        let stretch = speed.abs();
        let w = (w + 26. * stretch.x - 15. * stretch.y).clamp(54., panel.width - 22.);
        let h = (h + 21. * stretch.y - 10. * stretch.x).max(38.);
        let x = x.clamp(10. + w * 0.5, panel.width - 10. - w * 0.5);
        let y = y.min(panel.height - 20. - h * 0.5);
        (box_at(panel.x + x, panel.y + y, w, h), speed * 0.048)
    }

    pub fn advance(&mut self, dt: f32, show_focus: bool) -> bool {
        let mut moving = self.mixer.advance(dt, false);
        if show_focus {
            for (motion, target) in self
                .marker
                .iter_mut()
                .zip(Self::marker_target(self.selected))
            {
                if self.strength.value == 0. {
                    motion.snap(target);
                }
                motion.animate_to(target, Spring::new(0.31, 0.25));
                moving |= motion.step(dt);
            }
            self.strength.animate_to(1., Spring::SNAPPY);
            moving |= self.strength.step(dt);
        } else if self.strength.target != 0. {
            self.strength.snap(0.);
            moving = true;
        }
        moving |= self.ui.step(dt);
        moving
    }

    fn panel(&self, layout: Layout, hidden: bool) -> Rect {
        Self::panel_at(layout, hidden, self.mixer.extent())
    }

    fn panel_at(layout: Layout, hidden: bool, extent: f32) -> Rect {
        let x = if hidden {
            layout.w / 2.
        } else {
            layout.center.x
        };
        box_at(x, layout.h / 2., PANEL_WIDTH, PANEL.height + extent)
    }

    pub fn rail(&self, i: usize, layout: Layout, hidden: bool) -> Rect {
        let r = if i < 2 {
            rail_box(i)
        } else {
            self.mixer
                .motion
                .get(PANEL.rails[i].key)
                .map_or(rail_box(i), |p| p.rect)
        };
        within(self.panel(layout, hidden), r)
    }
}

impl Lab {
    pub(super) fn level_interact(&mut self, i: usize, event: Event) {
        let hit = Hit::Level(i);
        let rail = self.quick.rail(i, self.layout, self.hidden);
        let local = rail_box(i);
        let event = event.local(Vec2::new(rail.x - local.x, rail.y - local.y));
        if let Event::Press(mut p) = event {
            self.activate(hit);
            p.x = p.x.clamp(local.x, local.x + local.width);
            self.quick.ui.send(hit, Event::Press(p));
            if self.quick.slider(i).pressed() {
                self.drag = Some((hit, Vec2::ZERO));
            }
        } else {
            self.quick.ui.send(hit, event);
        }
        self.quick.commit_changes();
    }

    // This host handles its own optical picking and uses the public router
    // solely for navigation. Build the order on a key event, never per draw.
    fn quick_navigate(&mut self, direction: Direction) {
        use Direction::{Next, Previous};
        let panel = self.quick.panel(self.layout, self.hidden);
        let target = |key| {
            let [x, y, w, h] = Quick::marker_target(key);
            Target::new(key, box_at(panel.x + x, panel.y + y, w, h))
        };
        let after = if self.hidden {
            Hit::Tile(0)
        } else {
            INSPECTOR[0]
        };
        let mut tiles = [0, 1, 2].map(|i| target(Hit::Tile(i)));
        let mut inspector = INSPECTOR.map(|key| {
            Target::new(
                key,
                match key {
                    Hit::Mode(_) => self.mode_track().rect,
                    Hit::Slider(i) => self.material_rail(i),
                    _ => self.layout.save_bounds(),
                },
            )
            .enabled(!self.hidden)
        });
        if self.hidden {
            tiles[0] = tiles[0].neighbor(Previous, Hit::Level(4));
        } else {
            inspector[0] = inspector[0].neighbor(Previous, Hit::Level(4));
        }
        let levels = [
            target(Hit::Level(0)),
            target(Hit::Level(1)),
            target(Hit::Mixer).neighbor(Next, Hit::Level(2)),
        ];
        let mut apps = [2, 3, 4].map(|i| {
            target(Hit::Level(i))
                .scope(Hit::Mixer)
                .enabled(self.quick.open())
        });
        apps[0] = apps[0].neighbor(Previous, Hit::Mixer);
        apps[2] = apps[2].neighbor(Next, after);
        let current = self.focus.map_or(self.quick.selected, |i| INSPECTOR[i]);
        let source = if self.pad_focus {
            Source::Controller
        } else {
            Source::Keyboard
        };
        let nav = &mut self.quick.nav;
        nav.update(tiles.into_iter().chain(levels).chain(apps).chain(inspector));
        nav.focus(Some(current));
        nav.navigate(direction, source);
        if let Some(key) = nav.focused() {
            self.focus = INSPECTOR.iter().position(|&h| h == key);
            if self.focus.is_none() {
                self.quick.selected = key;
            }
        }
    }

    /// Up/down traverses the visible rows, then the material inspector.
    pub fn quick_command(&mut self, a: Action) -> bool {
        use Action::*;
        let q = &mut self.quick;
        match a {
            Up | Down => self.quick_navigate(if a == Up {
                Direction::Previous
            } else {
                Direction::Next
            }),
            Back if self.focus.is_none() && q.open() => q.expand(false),
            _ if self.focus.is_some() => return false,
            Confirm => match q.selected {
                Hit::Tile(i) => q.activate(Hit::Tile(i)),
                _ => q.expand(!q.open()),
            },
            Left | Right => {
                let right = a == Right;
                match q.selected {
                    Hit::Tile(_) | Hit::Level(_) => {
                        q.action(Event::Step(if right { 1 } else { -1 }))
                    }
                    Hit::Mixer => q.expand(right),
                    _ => return false,
                }
            }
            Move(x, _) if !self.frozen && x.abs() > 0.1 => match q.selected {
                Hit::Level(i) => q.adjust(i, q.levels[i] + x * 0.008),
                Hit::Tile(_) => q.action(Event::Step(if x > 0. { 1 } else { -1 })),
                _ => return false,
            },
            _ => return false,
        }
        self.auto = false;
        self.frozen = false;
        true
    }

    fn level(&mut self, i: usize, rail: Rect, c: &mut Canvas, opacity: f32) {
        let y = rail.center().y;
        let app = i >= 2;
        let color = Ink(COLORS[i], opacity);
        let x = rail.x - ICON_TO_RAIL;
        if app {
            c.fill(box_at(x, y, 34., 34.), 11., Ink(color.0, opacity * 0.15));
        }
        if i == 2 {
            // Music note. Keep the application rows identifiable without text.
            c.dot(x - 2., y + 5., 3.8, color);
            c.line([x + 1., y + 5.], [x + 1., y - 8.], 2.4, color);
            c.line([x + 1., y - 7.], [x + 7., y - 5.], 3.6, color);
        } else {
            let symbol = ["sun", "volume", "", "web", "chat"][i];
            icon(c, symbol, x, y, if app { 23. } else { 31. }, color);
        }
        self.quick
            .slider(i)
            .paint_reveal(c, level_bounds(rail), opacity);
        if !app || self.quick.open() && opacity > 0.8 {
            self.targets.push((
                box_at(rail.center().x, y, rail.width + 46., 38.),
                Hit::Level(i),
            ));
        }
    }

    fn tile(&mut self, i: usize, c: &mut Canvas, r: Rect) {
        self.quick.tile(i).paint_icon_fitted(
            c,
            r,
            self.quick.metrics.as_ref(),
            self.layout.scale,
            |c, p, size, ink| {
                icon(c, ["wifi", "bluetooth", "hdr"][i], p.x, p.y, size, ink);
            },
        );
        self.targets.push((r, Hit::Tile(i)));
    }

    fn mixer(&mut self, panel: Rect, pill: Rect, extent: f32, c: &mut Canvas) {
        let x = pill.x - PANEL.volume.rect.x + PANEL.disclosure.center().x;
        let y = pill.y + PANEL.disclosure.center().y - PANEL.volume.rect.y;
        let direction = 1. - 2. * (extent / EXPANSION).clamp(0., 1.);
        for d in [-1., 1.] {
            c.line(
                [x + d * 8., y - 4. * direction],
                [x, y + 4. * direction],
                2.8,
                WHITE,
            );
        }
        self.targets.push((box_at(x, y, 52., 52.), Hit::Mixer));
        // Reveal the application tracks in the expanding volume capsule.
        // Each needs enough space for its icon before it can take a click.
        for (i, row) in PANEL.rails.iter().enumerate().skip(2) {
            let Some(pose) = self.quick.mixer.motion.get(row.key) else {
                continue;
            };
            let rail = within(panel, pose.rect);
            let room = pill.y + pill.height - rail.center().y;
            let opacity = ((room - 17.) / 20.).clamp(0., pose.opacity);
            if opacity >= 0.01 {
                self.level(i, rail, c, opacity);
            }
        }
    }

    pub fn quick_draw<'a>(&mut self, f: &'a mut Drawing) -> &'a mut Canvas {
        // The panel, volume pill and disclosure arrow share one keyed sample.
        let extent = self.quick.mixer.extent();
        let p = Quick::panel_at(self.layout, self.hidden, extent);
        let x = p.x;
        let y = p.y;
        let mut m = self.material();
        m.finish = Material::panel().finish;
        m.dim = 0.26 - 0.20 * self.quick.slider(0).fraction();
        m.frost = m.frost.max(12.);
        m.specular = (m.specular + self.quick.tile(2).position() * 0.3).min(1.);
        f.scene.add(
            GlassPanel::new()
                .shape(Shape::Continuous(62.))
                .material(m)
                .surface(p),
        );
        f.ink.text(
            "Быстрые настройки",
            [x + 39., y + 43.],
            28.,
            WHITE,
            true,
            0.,
        );
        f.ink.dot(x + 505., y + 45., 4., MINT);
        f.ink.text("Демо", [x + 518., y + 44.], 16., MINT, true, 0.);
        let tiles: [Rect; 3] = std::array::from_fn(|i| {
            let r = within(p, tile_box(i));
            let tile = self.quick.tile(i);
            if self.layered {
                if let Some(badge) = tile.badge(r, m.frost) {
                    f.scene.add(badge);
                }
            } else {
                tile.paint_base(&mut f.underlay, r);
            }
            plate(f, self.layered, r);
            r
        });
        let brightness = within(p, PANEL.brightness.rect);
        let mut volume = within(p, PANEL.volume.rect);
        volume.height += extent;
        plate(f, self.layered, brightness);
        plate(f, self.layered, volume);

        // All controls share one optical plane. Only a visible gamepad marker
        // needs to refract that plane. Keep labels and handles above both.
        let ink = if self.pad_focus && self.focus.is_none() && self.quick.strength.value > 0.002 {
            let (marker, flow) = self.quick.highlight(p);
            let opacity = self.quick.strength.value.clamp(0., 1.);
            let radius = marker.width.min(marker.height) * 0.5;
            if self.layered {
                let focus = f.push_layer();
                focus.scene.set_light_angle(self.light.value);
                let mut m = Material::clear();
                m.depth = 16. * opacity;
                m.refraction = 0.76 * opacity;
                m.dispersion = 0.24 * opacity;
                m.specular = 0.58 * opacity;
                m.shadow.offset_y = 2.;
                m.shadow.blur = 7.;
                m.shadow.opacity = 0.16 * opacity;
                m.tint = Some(Color::hex(0x99efff).with_alpha(0.10 * opacity));
                focus
                    .scene
                    .add(Glass::new(marker).overlay(opacity).flow(flow).material(m));
                &mut focus.ink
            } else {
                f.ink.fill(marker, radius, Ink(MINT.0, 0.16 * opacity));
                if self.appearance.increase_contrast {
                    f.ink.outline(marker, radius, 2., Ink(MINT.0, opacity));
                }
                &mut f.ink
            }
        } else {
            &mut f.ink
        };
        for (i, tile) in tiles.into_iter().enumerate() {
            self.tile(i, ink, tile);
        }
        for i in 0..2 {
            self.level(i, within(p, rail_box(i)), ink, 1.);
        }
        self.mixer(p, volume, extent, ink);
        // A small steady keyboard cue costs no additional optical plane.
        // Only gamepad navigation animates the full lens.
        if self.key_focus && self.focus.is_none() && !self.pad_focus && !self.auto {
            let [cx, cy, _, h] = Quick::marker_target(self.quick.selected);
            let baseline = cy + h * 0.5 - 9.;
            if baseline < p.height - GUTTER {
                let (w, h) = if self.appearance.increase_contrast {
                    (36., 5.)
                } else {
                    (24., 3.)
                };
                ink.fill(box_at(p.x + cx, p.y + baseline, w, h), h * 0.5, MINT);
            }
        }
        ink
    }
}

fn plate(f: &mut Drawing, layered: bool, r: Rect) {
    let radius = PILL_HEIGHT * 0.5;
    if !layered {
        f.underlay.fill(r, radius, Ink(0xc3ebff, 0.11));
        return;
    }
    let mut m = Material::clear();
    m.depth = 15.;
    m.shadow.offset_y = 3.;
    m.shadow.blur = 9.;
    m.specular = 0.54;
    f.accents
        .add(Glass::new(r).shape(Shape::Rounded(radius)).material(m));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::View;
    use winit::keyboard::KeyCode;

    fn settle(lab: &mut Lab) {
        for _ in 0..180 {
            lab.update(1. / 60.);
        }
        assert!(!lab.update(1. / 60.));
    }

    fn click(lab: &mut Lab, hit: Hit) {
        lab.draw("DX12");
        let p = lab
            .targets
            .iter()
            .find(|(_, h)| *h == hit)
            .unwrap()
            .0
            .center();
        assert_eq!(lab.hit(p), Some(hit));
        lab.move_to(p);
        lab.press();
        lab.release();
    }

    #[test]
    fn held_knob_settles_without_moving_the_rail_or_its_neighbors() {
        let mut lab = Lab::new((1600, 900));
        lab.activate(Hit::Tab(4));
        settle(&mut lab);
        let knobs = |lab: &mut Lab| {
            assert!(lab.draw("DX12").layers.is_empty());
            [0, 1].map(|i| {
                let rail = lab.quick.rail(i, lab.layout, lab.hidden);
                lab.quick.slider(i).thumb(level_bounds(rail)).rect
            })
        };
        let [brightness, volume] = knobs(&mut lab);
        lab.move_to(volume.center());
        lab.press();
        settle(&mut lab);
        let [other, held] = knobs(&mut lab);
        assert_eq!(other, brightness);
        let fill = |r: Rect| r.x + 0.58 * r.width;
        assert!((fill(held) - fill(volume)).abs() < 0.001);
        assert_eq!(lab.quick.slider(1).preview(), 0.58);
        assert!((held.width - volume.width).abs() > 0.01);
        lab.release();
        settle(&mut lab);
        let [other, released] = knobs(&mut lab);
        assert_eq!(other, brightness);
        assert_eq!(released.width, volume.width);
        assert_eq!(released.height, volume.height);
    }

    #[test]
    fn mixer_pointer_capture_previews_and_cancels_without_changing_levels() {
        let mut lab = Lab::new((1600, 900));
        lab.activate(Hit::Tab(4));
        lab.activate(Hit::Mixer);
        settle(&mut lab);
        for i in 0..5 {
            lab.draw("DX12");
            let rail = lab.quick.rail(i, lab.layout, lab.hidden);
            let bounds = level_bounds(rail);
            let start = lab.quick.levels[i];
            let thumb = lab.quick.slider(i).thumb(bounds).rect;
            let p = thumb.center() + Vec2::X * (thumb.width * 0.3);
            lab.move_to(p);
            lab.press();
            assert!(lab.quick.slider(i).pressed());
            assert_eq!(lab.quick.slider(i).preview(), start);
            lab.update(0.1);
            lab.move_to(p + Vec2::X * (rail.width - thumb.width) * 0.1);
            assert!((lab.quick.slider(i).preview() - start - 0.1).abs() < 0.0001);
            assert_eq!(lab.quick.levels[i], start);
            lab.cancel_drag();
            lab.release();
            assert!(!lab.quick.slider(i).pressed());
            assert_eq!(lab.quick.slider(i).preview(), start);
            assert_eq!(lab.quick.levels[i], start);
        }
    }

    #[test]
    fn endpoint_capture_survives_an_unrelated_model_update() {
        let mut lab = Lab::new((1500, 1075));
        lab.activate(Hit::Tab(4));
        settle(&mut lab);
        lab.draw("test");
        let rail = lab.quick.rail(1, lab.layout, lab.hidden);
        for (x, expected) in [(rail.x - 22., 0.), (rail.x + rail.width + 22., 1.)] {
            let committed = lab.quick.levels[1];
            lab.move_to(Vec2::new(x, rail.center().y));
            lab.press();
            lab.quick.adjust(0, 0.25 + 0.5 * expected);
            lab.quick.sync();
            assert!(lab.quick.slider(1).pressed());
            assert_eq!(lab.quick.slider(1).preview(), expected);
            assert_eq!(lab.quick.levels[1], committed);
            lab.release();
            assert_eq!(lab.quick.levels[1], expected);
            assert_eq!(lab.quick.slider(1).value(), expected);
            settle(&mut lab);
        }
    }

    #[test]
    fn each_control_responds_to_its_own_travel_and_rest_size() {
        let mut q = Quick::default();
        let dt = 1. / 240.;
        assert!(!q.advance(dt, false));
        q.activate(Hit::Mixer);
        q.activate(Hit::Tile(2));
        // Matching fractional distances on the two different length rails.
        for i in [0, 2] {
            q.adjust(i, q.levels[i] - 0.08);
        }
        let strain = |s: &Slider| s.deformation().strain;
        let mut difference = 0_f32;
        for _ in 0..60 {
            q.advance(dt, false);
            difference = difference.max(strain(q.slider(0)).distance(strain(q.slider(2))));
            assert_eq!(strain(q.slider(1)), Vec2::ZERO);
        }
        assert!(difference > 0.0001);
        for _ in 0..480 {
            q.advance(dt, false);
        }
        assert!(!q.advance(dt, false));
        for i in 0..q.levels.len() {
            assert_eq!(strain(q.slider(i)), Vec2::ZERO);
        }
    }

    #[test]
    fn marker_reverses_without_teleporting() {
        let mut q = Quick::default();
        q.advance(0.1, true);
        q.activate(Hit::Tile(2));
        q.advance(0.06, true);
        let y = q.marker[1].value;
        let v = q.marker[1].velocity;
        assert!(y > tile_box(0).center().y && y < rail_box(1).center().y && v < 0.);
        let (r, flow) = q.highlight(q.panel(Layout::new((1600, 900)), false));
        assert!(flow.x > 0. && flow.y < 0.);
        assert!(r.height > q.marker[3].value);
        q.activate(Hit::Level(1));
        q.advance(0., true);
        assert_eq!((q.marker[1].value, q.marker[1].velocity), (y, v));
        for _ in 0..90 {
            q.advance(1. / 60., true);
        }
        assert_eq!(
            q.marker.map(|a| a.value),
            Quick::marker_target(Hit::Level(1))
        );
    }

    #[test]
    fn marker_is_exclusive_to_gamepad_input_and_starts_at_the_current_control() {
        let mut lab = Lab::new((1600, 900));
        lab.activate(Hit::Tab(4));
        settle(&mut lab);
        assert!(lab.draw("DX12").layers.is_empty());
        lab.pad_focus = true;
        lab.quick.activate(Hit::Tile(0));
        lab.update(1. / 60.);
        let frame = lab.draw("DX12");
        let marker = frame.layers[0].scene.layers()[0].parts[0].rect;
        let tile = lab
            .targets
            .iter()
            .find(|(_, h)| *h == Hit::Tile(0))
            .unwrap()
            .0;
        assert_eq!(marker.center(), tile.center());
        lab.pad_focus = false;
        assert!(lab.draw("DX12").layers.is_empty());
    }

    #[test]
    fn tile_row_shares_equal_widths_gaps_and_focus_geometry() {
        let tiles = [0, 1, 2].map(tile_box);
        assert_eq!(tiles[0].x, GUTTER);
        assert_eq!(tiles[2].x + tiles[2].width, PANEL_WIDTH - GUTTER);
        for pair in tiles.windows(2) {
            assert_eq!(pair[0].width, pair[1].width);
            assert_eq!(pair[1].x - pair[0].x - pair[0].width, TILE_GAP);
        }
        for (i, tile) in tiles.into_iter().enumerate() {
            let [x, y, w, h] = Quick::marker_target(Hit::Tile(i));
            assert_eq!(Vec2::new(x, y), tile.center());
            assert_eq!((w, h), (tile.width + 8., tile.height + 8.));
        }
    }

    #[test]
    fn only_inactive_icons_use_frost_and_all_five_enclosures_stay_clear() {
        let mut lab = Lab::new((1600, 900));
        lab.activate(Hit::Tab(4));
        settle(&mut lab);
        let check = |lab: &mut Lab, inactive: usize| {
            let frame = lab.draw("DX12");
            let mut circles = 0;
            let mut pills = 0;
            for layer in frame.scene.layers() {
                let part = &layer.parts[0];
                if part.rect.width == TILE_RADIUS * 2. && part.rect.height == TILE_RADIUS * 2. {
                    circles += 1;
                    assert!(part.material.frost > 0.);
                    assert!(part.material.tint.is_some());
                }
            }
            for layer in frame.accents.layers() {
                let part = &layer.parts[0];
                if part.rect.height == PILL_HEIGHT {
                    pills += 1;
                    assert_eq!(part.material.frost, 0.);
                    assert!(part.material.tint.is_none());
                }
            }
            assert_eq!((circles, pills), (inactive, 5));
        };
        check(&mut lab, 1);
        click(&mut lab, Hit::Tile(2));
        settle(&mut lab);
        check(&mut lab, 0);
        click(&mut lab, Hit::Tile(1));
        settle(&mut lab);
        check(&mut lab, 1);
    }

    #[test]
    fn cached_layout_survives_value_changes_and_invalidates_absolute_targets_on_resize() {
        let mut lab = Lab::new((1200, 860));
        lab.activate(Hit::Tab(4));
        settle(&mut lab);
        let sample = |lab: &mut Lab| {
            lab.draw("DX12");
            lab.targets
                .iter()
                .find(|(_, hit)| *hit == Hit::Tile(0))
                .unwrap()
                .0
        };
        let tile = sample(&mut lab);
        lab.quick.adjust(0, 0.2);
        settle(&mut lab);
        assert_eq!(tile, sample(&mut lab));
        lab.resize((2560, 1290));
        assert!(lab.targets.is_empty());
        assert_eq!(lab.layout.scale, 1.5);
        let next = sample(&mut lab);
        assert_ne!(tile.x, next.x);
        assert_eq!(
            next,
            within(lab.quick.panel(lab.layout, lab.hidden), PANEL.tiles[0].hit)
        );
        let overflow = PANEL.tiles[0].visual;
        assert!(overflow.width > tile.width);
        assert_eq!(next.width, tile.width);
    }

    #[test]
    fn inline_mixer_keeps_disclosure_and_track_targets_separate() {
        for size in [(936, 810), (1500, 1075), (2520, 1290), (3840, 2160)] {
            let mut lab = Lab::new(size);
            lab.activate(Hit::Tab(4));
            settle(&mut lab);
            for _ in 0..2 {
                let panel = lab.quick.panel(lab.layout, lab.hidden);
                lab.draw("DX12");
                for i in 0..3 {
                    let pill = within(panel, tile_box(i));
                    for rel in [ICON_X, pill.width - 22.] {
                        let p = Vec2::new(pill.x + rel, pill.center().y);
                        assert_eq!(lab.hit(p), Some(Hit::Tile(i)));
                    }
                }
                let volume = lab.quick.rail(1, lab.layout, lab.hidden);
                let right = volume.x + volume.width;
                let disclose = Vec2::new(panel.x + PANEL.disclosure.center().x, volume.center().y);
                assert_eq!(lab.hit(disclose), Some(Hit::Mixer));
                assert_eq!(
                    lab.hit(Vec2::new(right + 22., disclose.y)),
                    Some(Hit::Level(1))
                );
                let initial = lab.quick.levels[1];
                click(&mut lab, Hit::Mixer);
                settle(&mut lab);
                let open = lab.quick.panel(lab.layout, lab.hidden);
                assert_eq!(open.height - panel.height, EXPANSION);
                assert_eq!(lab.quick.levels[1], initial);
                lab.draw("DX12");
                for i in 2..5 {
                    let rail = lab.quick.rail(i, lab.layout, lab.hidden);
                    assert!(rail.center().y + 17. < open.y + open.height - GUTTER);
                    assert_eq!(lab.hit(rail.center()), Some(Hit::Level(i)));
                }
                click(&mut lab, Hit::Mixer);
                lab.draw("DX12");
                assert!(
                    !lab.targets
                        .iter()
                        .any(|&(_, h)| matches!(h, Hit::Level(2..)))
                );
                settle(&mut lab);
                lab.command(Action::ToggleLayers);
            }
        }
    }

    #[test]
    fn optical_planes_and_pointer_tracking() {
        let mut lab = Lab::new((720, 450));
        click(&mut lab, Hit::Tab(4));
        settle(&mut lab);
        let frame = lab.draw("DX12");
        assert!(frame.layers.is_empty());
        assert!(frame.is_layered());
        assert!(!lab.targets.iter().any(|&(_, h)| h == Hit::Level(2)));
        for i in 0..3 {
            let on = lab.quick.tiles[i];
            click(&mut lab, Hit::Tile(i));
            assert_eq!(lab.quick.tiles[i], !on);
        }
        click(&mut lab, Hit::Mixer);
        settle(&mut lab);
        let frame = lab.draw("DX12");
        assert!(frame.layers.is_empty());
        assert!(frame.is_layered());
        for i in 0..5 {
            let rail = lab.quick.rail(i, lab.layout, lab.hidden);
            lab.move_to(rail.center());
            lab.press();
            assert_eq!(lab.quick.slider(i).preview(), 0.5);
            lab.move_to(rail.center() - Vec2::X * rail.width);
            assert_eq!(lab.quick.slider(i).preview(), 0.);
            lab.move_to(rail.center() + Vec2::X * rail.width);
            lab.release();
            assert_eq!(lab.quick.levels[i], 1.);
        }
        lab.command(Action::ToggleLayers);
        assert!(!lab.draw("DX12").is_layered());
        click(&mut lab, Hit::Level(4));
        assert_eq!(lab.quick.levels[4], 0.5);
        assert_eq!(lab.profile, glass_lab::Profile::default());
    }

    #[test]
    fn collapse_cancels_pending_drag_and_reversal_keeps_sheet_and_ink() {
        let mut lab = Lab::new((1500, 1075));
        lab.activate(Hit::Tab(4));
        lab.activate(Hit::Mixer);
        settle(&mut lab);
        lab.draw("test");
        let point = lab.quick.rail(2, lab.layout, false).center();
        let committed = lab.quick.levels[2];
        lab.move_to(point);
        lab.press();
        assert!(lab.quick.slider(2).pressed());
        lab.command(Action::Back);
        assert!(!lab.quick.slider(2).pressed());
        assert_ne!(lab.hit(point), Some(Hit::Level(2)));
        lab.release();
        assert_eq!(lab.quick.levels[2], committed);
        lab.update(0.06);
        let key = PANEL.rails[2].key;
        let before = lab.quick.mixer.motion.get(key).unwrap();
        assert!(!lab.quick.mixer.motion.interactive(key));
        let extent = lab.quick.mixer.extent();
        lab.resize((2560, 1290));
        lab.activate(Hit::Mixer);
        lab.quick.mixer.advance(0., false);
        assert_eq!(lab.quick.mixer.motion.get(key), Some(before));
        assert_eq!(lab.quick.mixer.extent(), extent);
        assert!(!lab.quick.mixer.advance(0., true));
        assert_eq!(lab.quick.mixer.extent(), EXPANSION);
        assert!(lab.quick.mixer.motion.interactive(key));
    }

    #[test]
    fn reduced_motion_retires_closing_mixer_rows_after_resize() {
        let mut lab = Lab::new((1600, 900));
        lab.activate(Hit::Tab(4));
        lab.activate(Hit::Mixer);
        settle(&mut lab);
        let levels = lab.quick.levels;
        lab.activate(Hit::Mixer);
        for _ in 0..8 {
            lab.update(1. / 120.);
        }
        let extent = lab.quick.mixer.extent();
        assert!(extent > 0. && extent < EXPANSION);
        lab.resize((1240, 900));
        assert_eq!(extent, lab.quick.mixer.extent());
        assert!(!lab.quick.mixer.advance(0., true));
        assert_eq!(lab.quick.mixer.extent(), 0.);
        assert_eq!(lab.quick.mixer.motion.iter().count(), 1);
        assert!(!lab.quick.mixer.advance(1. / 120., false));
        lab.draw("DX12");
        assert!(
            !lab.targets
                .iter()
                .any(|(_, h)| matches!(h, Hit::Level(2..)))
        );
        assert_eq!(lab.quick.levels, levels);
    }

    #[test]
    fn hidden_inspector_wraps_through_open_scope_and_keyboard_never_adds_a_lens() {
        let mut lab = Lab::new((1500, 1075));
        lab.activate(Hit::Tab(4));
        lab.activate(Hit::Hide);
        lab.activate(Hit::Mixer);
        settle(&mut lab);
        let down = |l: &mut Lab| assert!(View::keyboard(l, KeyCode::ArrowDown, false));
        for hit in [Hit::Level(3), Hit::Level(4), Hit::Tile(0)] {
            down(&mut lab);
            assert_eq!(lab.quick.selected, hit);
            assert_eq!(lab.focus, None);
            assert!(lab.key_focus && !lab.pad_focus);
            assert!(lab.draw("test").layers.is_empty());
        }
        lab.pad_command(Action::Up);
        lab.update(1. / 60.);
        assert!(lab.pad_focus && !lab.key_focus);
        assert_eq!(lab.quick.selected, Hit::Level(4));
        assert_eq!(lab.draw("test").layers.len(), 1);
        lab.command(Action::Back);
        assert_eq!(lab.quick.selected, Hit::Mixer);
        down(&mut lab);
        assert_eq!(lab.quick.selected, Hit::Tile(0));
        lab.pointer_moved(Vec2::new(600., 450.));
        assert!(!lab.key_focus && !lab.pad_focus);
    }

    #[test]
    fn keyboard_and_controller_share_the_mixer_and_focus() {
        let mut lab = Lab::new((1280, 720));
        assert!(View::keyboard(&mut lab, KeyCode::Digit5, false));
        assert_eq!(lab.active, 4);
        lab.command(Action::Up);
        assert_eq!(lab.quick.selected, Hit::Level(0));
        lab.command(Action::Left);
        assert!(lab.quick.levels[0] < 0.76);
        lab.command(Action::Up);
        lab.command(Action::Confirm);
        assert!(lab.quick.tiles[2]);
        lab.activate(Hit::Reset);
        lab.command(Action::Down);
        assert_eq!(lab.quick.selected, Hit::Mixer);
        lab.command(Action::Confirm);
        lab.update(0.08);
        let mid = lab.quick.mixer.extent();
        assert!(mid > 0. && mid < EXPANSION);
        lab.command(Action::Freeze);
        assert!(!lab.update(0.4));
        assert_eq!(lab.quick.mixer.extent(), mid);
        lab.command(Action::Back);
        assert_eq!(lab.quick.mixer.extent(), mid);
        assert!(!lab.quick.open());
        lab.command(Action::Confirm);
        settle(&mut lab);
        assert_eq!(lab.quick.selected, Hit::Level(2));
        lab.command(Action::Down);
        lab.command(Action::Right);
        assert!(lab.quick.levels[3] > 0.36);
        lab.command(Action::Down);
        lab.command(Action::Down);
        assert_eq!(lab.focus, Some(0));
        lab.command(Action::Up);
        assert_eq!(lab.focus, None);
        assert_eq!(lab.quick.selected, Hit::Level(4));
        lab.command(Action::Next);
        assert_eq!(lab.active, 5);
        lab.command(Action::Next);
        assert_eq!(lab.active, 0);
        lab.command(Action::Prev);
        assert_eq!(lab.active, 5);
        lab.command(Action::Prev);
        assert_eq!(lab.active, 4);
        assert!(lab.quick.open());
    }
}

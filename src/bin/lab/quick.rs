//! Local simulation only. All settings live with the current Lab instance.
use super::{
    draw::{MINT, WHITE, box_at, icon},
    model::{Hit, Lab, Layout, slider_grab, slider_thumb},
    pad::Action,
};
use glass_lab::{
    fluid::Droplet,
    optics::{Animated, Color, Glass, Material, Rect, Shape, Spring, Vec2},
    view::{Canvas, Drawing, Ink},
};

const ORDER: [Hit; 9] = [
    Hit::Tile(0),
    Hit::Tile(1),
    Hit::Tile(2),
    Hit::Level(0),
    Hit::Level(1),
    Hit::Mixer,
    Hit::Level(2),
    Hit::Level(3),
    Hit::Level(4),
];
const COLORS: [u32; 5] = [0xffdb94, MINT.0, 0xbfb1ff, 0x7adfff, 0xffafad];
// Shared panel-local geometry for glass, pointer targets and gamepad focus.
const PANEL_WIDTH: f32 = 620.;
const GUTTER: f32 = 28.;
const FULL_WIDTH: f32 = PANEL_WIDTH - 2. * GUTTER;
const TILE_GAP: f32 = 12.;
const TILE_WIDTH: f32 = (FULL_WIDTH - 2. * TILE_GAP) / 3.;
const TILE_RADIUS: f32 = 28.;
const TILE_Y: f32 = 117.;
const ICON_X: f32 = 44.;
const PILL_HEIGHT: f32 = 82.;
const BRIGHTNESS_Y: f32 = 213.;
const VOLUME_Y: f32 = 309.;
const CHEVRON_X: f32 = PANEL_WIDTH - GUTTER - 40.;
const APP_PITCH: f32 = 54.;
const EXPANSION: f32 = 3. * APP_PITCH + 10.;

fn tile_box(i: usize) -> Rect {
    let x = GUTTER + i as f32 * (TILE_WIDTH + TILE_GAP);
    Rect::new(x, TILE_Y - PILL_HEIGHT * 0.5, TILE_WIDTH, PILL_HEIGHT)
}

fn rail_box(i: usize) -> Rect {
    let x = GUTTER + if i < 2 { 84. } else { 108. };
    let end = if i == 0 {
        PANEL_WIDTH - GUTTER - 41.
    } else {
        CHEVRON_X - 52.
    };
    let (y, h) = match i {
        0 => (BRIGHTNESS_Y, 8.),
        1 => (VOLUME_Y, 8.),
        _ => (VOLUME_Y + 66. + (i - 2) as f32 * APP_PITCH, 7.),
    };
    Rect::new(x, y - h * 0.5, end - x, h)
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

pub struct Quick {
    levels: [Animated; 5],
    tiles: [Animated; 3],
    knobs: [Droplet; 5],
    mixer: Animated,
    selected: Hit,
    marker: [Animated; 4],
    strength: Animated,
}
impl Default for Quick {
    fn default() -> Self {
        let at = |v| Animated::new(v, Spring::SNAPPY);
        Self {
            levels: [0.76, 0.58, 0.82, 0.36, 0.64].map(at),
            tiles: [1., 1., 0.].map(at),
            knobs: [Droplet::default(); 5],
            mixer: at(0.),
            selected: Hit::Level(1),
            marker: Self::marker_target(Hit::Level(1)).map(at),
            strength: at(0.),
        }
    }
}

impl Quick {
    pub fn open(&self) -> bool {
        self.mixer.target > 0.
    }
    pub fn stick_target(&self) -> Option<f32> {
        match self.selected {
            Hit::Level(i) => Some(self.levels[i].target),
            Hit::Tile(i) => Some(self.tiles[i].target),
            _ => None,
        }
    }
    fn expand(&mut self, open: bool) {
        self.mixer
            .animate_to(open as u8 as f32, Spring::new(0.47, 0.22));
        self.selected = if open { Hit::Level(2) } else { Hit::Mixer };
    }
    pub fn activate(&mut self, hit: Hit) {
        self.selected = hit;
        match hit {
            Hit::Tile(i) => {
                let t = &mut self.tiles[i];
                t.animate_to(1. - t.target, Spring::new(0.36, 0.35));
            }
            Hit::Mixer => self.expand(!self.open()),
            _ => {}
        }
    }
    pub fn adjust(&mut self, i: usize, value: f32) {
        self.levels[i].animate_to(value.clamp(0., 1.), Spring::INTERACTIVE);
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
        self.tiles[2].animate_to((1.7..5.5).contains(&t) as u8 as f32, Spring::SNAPPY);
    }
    // Panel-local centre and size. Retarget all four springs without
    // snapping when a second navigation input arrives during the first.
    fn marker_target(hit: Hit) -> [f32; 4] {
        match hit {
            Hit::Tile(i) => {
                let r = tile_box(i);
                [r.center().x, TILE_Y, r.width + 8., r.height + 8.]
            }
            Hit::Level(0) => [
                PANEL_WIDTH * 0.5,
                BRIGHTNESS_Y,
                FULL_WIDTH + 8.,
                PILL_HEIGHT + 8.,
            ],
            Hit::Level(1) => {
                // Leave the disclosure button outside the selected rail.
                let end = CHEVRON_X - 26.;
                [
                    (GUTTER + end) * 0.5,
                    VOLUME_Y,
                    end - GUTTER,
                    PILL_HEIGHT - 4.,
                ]
            }
            Hit::Level(i) => [
                PANEL_WIDTH * 0.5,
                rail_box(i).center().y,
                FULL_WIDTH - 24.,
                APP_PITCH - 6.,
            ],
            _ => [CHEVRON_X, VOLUME_Y, 52., 52.],
        }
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

    pub fn advance(&mut self, dt: f32, pressed_level: Option<usize>, show_focus: bool) -> bool {
        let mut moving = self.mixer.step(dt);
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
        for tile in &mut self.tiles {
            moving |= tile.step(dt);
        }
        // The springs store fractions. Shape response uses speed along the
        // actual rail in logical points/s, independent of screen DPI.
        for (i, (motion, drop)) in self.levels.iter_mut().zip(&mut self.knobs).enumerate() {
            moving |= motion.step(dt);
            let velocity = Vec2::X * ((rail_box(i).width - knob_size(i).x) * motion.velocity);
            let pressure = if pressed_level == Some(i) { 1. } else { 0. };
            moving |= drop.step(dt, knob_size(i), velocity, pressure);
        }
        moving
    }

    fn thumb(&self, i: usize, rail: Rect, opacity: f32) -> Rect {
        // Keep the pressure and velocity response without a glass pass.
        // The deformation follows the rail, so the value stays under the grab.
        let pose = self.knobs[i].sample();
        let stretch = (1. + 2. * pose.strain.x).clamp(0.9, 1.2);
        let size = knob_size(i) * Vec2::new(stretch, stretch.recip()) * pose.scale * opacity;
        slider_thumb(rail, size, self.levels[i].value)
    }

    pub(super) fn grab(&self, i: usize, rail: Rect, p: Vec2) -> (Vec2, f32) {
        slider_grab(
            rail,
            self.thumb(i, rail, 1.),
            self.levels[i].value.clamp(0., 1.),
            p,
        )
    }

    fn panel(&self, layout: Layout, hidden: bool) -> Rect {
        let x = if hidden {
            layout.w / 2.
        } else {
            layout.center.x
        };
        box_at(
            x,
            layout.h / 2.,
            PANEL_WIDTH,
            VOLUME_Y + PILL_HEIGHT * 0.5 + GUTTER + EXPANSION * self.mixer.value.max(0.),
        )
    }

    pub fn rail(&self, i: usize, layout: Layout, hidden: bool) -> Rect {
        within(self.panel(layout, hidden), rail_box(i))
    }
}

impl Lab {
    /// Up/down traverses the visible rows, then the material inspector.
    pub fn quick_command(&mut self, a: Action) -> bool {
        use Action::*;
        let q = &mut self.quick;
        match a {
            Up | Down => {
                let rows = if q.open() { ORDER.len() } else { 6 };
                let count = rows + if self.hidden { 0 } else { 7 };
                let i = self.focus.map_or_else(
                    || ORDER.iter().position(|&h| h == q.selected).unwrap_or(0),
                    |n| n + rows,
                );
                let next = (i + if a == Up { count - 1 } else { 1 }) % count;
                self.focus = next.checked_sub(rows);
                if next < rows {
                    q.selected = ORDER[next];
                }
            }
            Back if self.focus.is_none() && q.open() => q.expand(false),
            _ if self.focus.is_some() => return false,
            Confirm => match q.selected {
                Hit::Tile(i) => q.activate(Hit::Tile(i)),
                _ => q.expand(!q.open()),
            },
            Left | Right => {
                let right = a == Right;
                match q.selected {
                    Hit::Tile(i) => q.tiles[i].animate_to(right as u8 as f32, Spring::SNAPPY),
                    Hit::Level(i) => {
                        q.adjust(i, q.levels[i].target + if right { 0.05 } else { -0.05 })
                    }
                    Hit::Mixer => q.expand(right),
                    _ => return false,
                }
            }
            Move(x, _) if !self.frozen && x.abs() > 0.1 => match q.selected {
                Hit::Level(i) => q.adjust(i, q.levels[i].target + x * 0.008),
                Hit::Tile(i) => q.tiles[i].animate_to((x > 0.) as u8 as f32, Spring::SNAPPY),
                _ => return false,
            },
            _ => return false,
        }
        self.auto = false;
        self.frozen = false;
        true
    }

    fn level(&mut self, i: usize, c: &mut Canvas, opacity: f32) {
        let rail = self.quick.rail(i, self.layout, self.hidden);
        let y = rail.center().y;
        let level = self.quick.levels[i];
        let value = level.value.clamp(0., 1.);
        let app = i >= 2;
        let color = Ink(COLORS[i], opacity);
        let panel = self.quick.panel(self.layout, self.hidden);
        let x = panel.x + GUTTER + ICON_X + if app { 24. } else { 0. };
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
        c.fill(rail, rail.height * 0.5, Ink(0xbfd9f8, 0.22 * opacity));
        if value > 0. {
            c.fill(
                Rect {
                    width: rail.width * value,
                    ..rail
                },
                rail.height.min(rail.width * value) * 0.5,
                color,
            );
        }
        let thumb = self.quick.thumb(i, rail, opacity);
        c.fill(thumb, thumb.height * 0.5, Ink(WHITE.0, opacity));
        if !app || self.quick.open() && opacity > 0.8 {
            self.targets.push((
                box_at(rail.center().x, y, rail.width + 46., 38.),
                Hit::Level(i),
            ));
        }
    }

    fn tile(&mut self, i: usize, c: &mut Canvas, r: Rect) {
        let x = r.x + ICON_X;
        let y = r.center().y;
        let on = self.quick.tiles[i].value.clamp(0., 1.);
        if on > 0. {
            c.dot(x, y, TILE_RADIUS, Ink(MINT.0, on));
        }
        let ink = if on > 0.25 { Ink(0x072331, 1.) } else { WHITE };
        let size = 28. - 3. * (on * std::f32::consts::PI).sin();
        icon(c, ["wifi", "bluetooth", "hdr"][i], x, y, size, ink);
        let left = x + TILE_RADIUS + 12.;
        // The connection names are local demo values, like the mixer apps.
        if let Some(&(title, name)) = [("Wi-Fi", "Home"), ("Bluetooth", "DualSense")].get(i) {
            c.text(title, [left, y - 12.], 16., WHITE, true, 0.);
            // Fade through the midpoint so the two names never overlap.
            let status = if on >= 0.5 { name } else { "Выкл." };
            let opacity = (2. * on - 1.).abs();
            c.text(
                status,
                [left, y + 10.],
                15.,
                Ink(0xd3e0f6, opacity),
                false,
                0.,
            );
        } else {
            c.text("HDR", [left, y - 1.], 19., WHITE, true, 0.);
        }
        self.targets.push((r, Hit::Tile(i)));
    }

    fn mixer(&mut self, pill: Rect, c: &mut Canvas) {
        let x = pill.x - GUTTER + CHEVRON_X;
        let y = pill.y + PILL_HEIGHT * 0.5;
        let direction = 1. - 2. * self.quick.mixer.value.clamp(0., 1.);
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
        for i in 2..COLORS.len() {
            let rail = self.quick.rail(i, self.layout, self.hidden);
            let room = pill.y + pill.height - rail.center().y;
            let opacity = ((room - 17.) / 20.).clamp(0., 1.);
            if opacity >= 0.01 {
                self.level(i, c, opacity);
            }
        }
    }

    pub fn quick_draw<'a>(&mut self, f: &'a mut Drawing) -> &'a mut Canvas {
        let p = self.quick.panel(self.layout, self.hidden);
        let x = p.x;
        let y = p.y;
        let mut m = self.material();
        m.dim = 0.62 - 0.24 * self.quick.levels[0].value;
        m.frost = m.frost.max(14.);
        m.specular = (m.specular + self.quick.tiles[2].value * 0.3).min(1.);
        f.scene
            .add(Glass::new(p).shape(Shape::Rounded(44.)).material(m));
        f.underlay.fill(p, 44., Ink(0x061328, 0.29));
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
            let off = 1. - self.quick.tiles[i].value.clamp(0., 1.);
            if off > 0. {
                // Inset the matte circle in the frosted base, before the clear
                // enclosure. All five enclosures share one sharp upper pass.
                let cx = r.x + ICON_X;
                let cy = r.center().y;
                if self.layered {
                    let mut badge = Material::clear();
                    badge.frost = m.frost.max(18.);
                    badge.dim = 0.32;
                    badge.depth = 8.;
                    badge.specular = 0.34 * off;
                    badge.shadow.opacity = 0.;
                    badge.tint = Some(Color::hex(0xd7faff).with_alpha(0.18));
                    let size = TILE_RADIUS * 2.;
                    f.scene
                        .add(Glass::new(box_at(cx, cy, size, size)).material(badge));
                } else {
                    f.underlay
                        .dot(cx, cy, TILE_RADIUS, Ink(0xc3ebff, 0.18 * off));
                }
            }
            plate(f, self.layered, r);
            r
        });
        let brightness = box_at(p.center().x, y + BRIGHTNESS_Y, FULL_WIDTH, PILL_HEIGHT);
        let volume = Rect::new(
            x + GUTTER,
            y + VOLUME_Y - PILL_HEIGHT * 0.5,
            FULL_WIDTH,
            p.height - GUTTER - (VOLUME_Y - PILL_HEIGHT * 0.5),
        );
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
                focus.scene.add(Glass::new(marker).flow(flow).material(m));
                &mut focus.ink
            } else {
                f.ink.fill(marker, radius, Ink(MINT.0, 0.16 * opacity));
                &mut f.ink
            }
        } else {
            &mut f.ink
        };
        for (i, tile) in tiles.into_iter().enumerate() {
            self.tile(i, ink, tile);
        }
        for i in 0..2 {
            self.level(i, ink, 1.);
        }
        self.mixer(volume, ink);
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
                lab.quick
                    .thumb(i, lab.quick.rail(i, lab.layout, lab.hidden), 1.)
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
        assert_eq!(lab.quick.levels[1].target, 0.58);
        assert!((held.width - volume.width).abs() > 0.01);
        lab.release();
        settle(&mut lab);
        let [other, released] = knobs(&mut lab);
        assert_eq!(other, brightness);
        assert_eq!(released.width, volume.width);
        assert_eq!(released.height, volume.height);
    }

    #[test]
    fn each_control_responds_to_its_own_travel_and_rest_size() {
        let mut q = Quick::default();
        let dt = 1. / 240.;
        assert!(!q.advance(dt, None, false));
        q.activate(Hit::Mixer);
        q.activate(Hit::Tile(2));
        // Matching fractional distances on the two different length rails.
        for i in [0, 2] {
            q.adjust(i, q.levels[i].target - 0.08);
        }
        let strain = |d: &Droplet| d.sample().strain;
        let mut difference = 0_f32;
        for _ in 0..60 {
            q.advance(dt, None, false);
            difference = difference.max(strain(&q.knobs[0]).distance(strain(&q.knobs[2])));
            assert_eq!(strain(&q.knobs[1]), Vec2::ZERO);
        }
        assert!(difference > 0.0001);
        for _ in 0..480 {
            q.advance(dt, None, false);
        }
        assert!(!q.advance(dt, None, false));
        for drop in &q.knobs {
            assert_eq!(strain(drop), Vec2::ZERO);
        }
    }

    #[test]
    fn marker_reverses_without_teleporting() {
        let mut q = Quick::default();
        q.advance(0.1, None, true);
        q.activate(Hit::Tile(2));
        q.advance(0.06, None, true);
        let y = q.marker[1].value;
        let v = q.marker[1].velocity;
        assert!(y > TILE_Y && y < VOLUME_Y && v < 0.);
        let (r, flow) = q.highlight(q.panel(Layout::new((1600, 900)), false));
        assert!(flow.x > 0. && flow.y < 0.);
        assert!(r.height > q.marker[3].value);
        q.activate(Hit::Level(1));
        q.advance(0., None, true);
        assert_eq!((q.marker[1].value, q.marker[1].velocity), (y, v));
        for _ in 0..90 {
            q.advance(1. / 60., None, true);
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
    fn inline_mixer_keeps_disclosure_and_track_targets_separate() {
        for size in [(1280, 720), (3840, 2160)] {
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
                let disclose = Vec2::new(panel.x + CHEVRON_X, volume.center().y);
                assert_eq!(lab.hit(disclose), Some(Hit::Mixer));
                assert_eq!(
                    lab.hit(Vec2::new(right + 22., disclose.y)),
                    Some(Hit::Level(1))
                );
                let initial = lab.quick.levels[1].target;
                click(&mut lab, Hit::Mixer);
                settle(&mut lab);
                let open = lab.quick.panel(lab.layout, lab.hidden);
                assert_eq!(open.height - panel.height, EXPANSION);
                assert_eq!(lab.quick.levels[1].target, initial);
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
            let on = lab.quick.tiles[i].target;
            click(&mut lab, Hit::Tile(i));
            assert_eq!(lab.quick.tiles[i].target, 1. - on);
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
            assert_eq!(lab.quick.levels[i].target, 0.5);
            lab.move_to(rail.center() - Vec2::X * rail.width);
            assert_eq!(lab.quick.levels[i].target, 0.);
            lab.move_to(rail.center() + Vec2::X * rail.width);
            lab.release();
            assert_eq!(lab.quick.levels[i].target, 1.);
        }
        lab.command(Action::ToggleLayers);
        assert!(!lab.draw("DX12").is_layered());
        click(&mut lab, Hit::Level(4));
        assert_eq!(lab.quick.levels[4].target, 0.5);
        assert_eq!(lab.profile, glass_lab::Profile::default());
    }

    #[test]
    fn keyboard_and_controller_share_the_mixer_and_focus() {
        let mut lab = Lab::new((1280, 720));
        assert!(View::keyboard(&mut lab, KeyCode::Digit5, false));
        assert_eq!(lab.active, 4);
        lab.command(Action::Up);
        assert_eq!(lab.quick.selected, Hit::Level(0));
        lab.command(Action::Left);
        assert!(lab.quick.levels[0].target < 0.76);
        lab.command(Action::Up);
        lab.command(Action::Confirm);
        assert_eq!(lab.quick.tiles[2].target, 1.);
        lab.activate(Hit::Reset);
        lab.command(Action::Down);
        assert_eq!(lab.quick.selected, Hit::Mixer);
        lab.command(Action::Confirm);
        lab.update(0.08);
        let mid = lab.quick.mixer.value;
        assert!(mid > 0. && mid < 1.);
        lab.command(Action::Freeze);
        assert!(!lab.update(0.4));
        assert_eq!(lab.quick.mixer.value, mid);
        lab.command(Action::Back);
        assert_eq!(lab.quick.mixer.value, mid);
        assert!(!lab.quick.open());
        lab.command(Action::Confirm);
        settle(&mut lab);
        assert_eq!(lab.quick.selected, Hit::Level(2));
        lab.command(Action::Down);
        lab.command(Action::Right);
        assert!(lab.quick.levels[3].target > 0.36);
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

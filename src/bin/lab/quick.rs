//! Local simulation only. All settings live with the current Lab instance.
use super::{
    draw::{MINT, SOFT, WHITE, box_at, icon},
    model::{Hit, Lab, Layout},
    pad::Action,
};
use glass_lab::{
    fluid::Droplet,
    optics::{Animated, Color, Glass, Material, Rect, Scene, Shape, Spring, Vec2},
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
const TILE_TRAVEL: f32 = 26.;
const TILE_SIZE: Vec2 = Vec2::new(32., 30.);
const RAIL_WIDTH: [f32; 5] = [492., 492., 268., 268., 268.];

fn knob_size(index: usize, selected: bool) -> Vec2 {
    let height = if index < 2 { 34. } else { 25. } + if selected { 5. } else { 0. };
    Vec2::new(1.56 * height, height)
}

pub struct Quick {
    levels: [Animated; 5],
    tiles: [Animated; 3],
    knobs: [Droplet; 5],
    switches: [Droplet; 3],
    mixer: Animated,
    selected: Hit,
    marker: [Animated; 4],
}
impl Default for Quick {
    fn default() -> Self {
        let at = |v| Animated::new(v, Spring::SNAPPY);
        Self {
            levels: [0.76, 0.58, 0.82, 0.36, 0.64].map(at),
            tiles: [1., 1., 0.].map(at),
            knobs: [Droplet::default(); 5],
            switches: [Droplet::default(); 3],
            mixer: at(0.),
            selected: Hit::Level(1),
            marker: Self::marker_target(Hit::Level(1)).map(at),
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
            Hit::Tile(i) => [117. + i as f32 * 188., 133., 176., 100.],
            Hit::Level(i @ 0..=1) => [305., 244. + i as f32 * 94., 552., 86.],
            Hit::Level(i) => [305., 479.5 + (i - 2) as f32 * 46., 526., 43.],
            _ => [305., 429., 552., 64.],
        }
    }

    fn highlight(&self, panel: Rect) -> Rect {
        let [x, y, w, h] = self.marker.map(|a| a.value);
        // Keep the focus inside the sheet during reversible mixer transitions.
        let y = y.min(panel.height - 29. - h * 0.5);
        box_at(panel.x + x, panel.y + y, w, h)
    }

    pub fn advance(&mut self, dt: f32, pressed_level: Option<usize>) -> bool {
        let mut moving = self.mixer.step(dt);
        for (motion, target) in self
            .marker
            .iter_mut()
            .zip(Self::marker_target(self.selected))
        {
            motion.animate_to(target, Spring::SNAPPY);
            moving |= motion.step(dt);
        }
        // The springs store fractions. Shape response uses speed along the
        // actual rail in logical points/s, independent of screen DPI.
        for (motion, drop) in self.tiles.iter_mut().zip(&mut self.switches) {
            moving |= motion.step(dt);
            let velocity = Vec2::X * (TILE_TRAVEL * motion.velocity);
            moving |= drop.step(dt, TILE_SIZE, velocity, 0.);
        }
        for (i, (motion, drop)) in self.levels.iter_mut().zip(&mut self.knobs).enumerate() {
            moving |= motion.step(dt);
            let velocity = Vec2::X * (RAIL_WIDTH[i] * motion.velocity);
            let pressure = if pressed_level == Some(i) { 1. } else { 0. };
            // Focus and mixer reveal change the drawing size temporarily.
            // Use each knob's resting size for a continuous response.
            moving |= drop.step(dt, knob_size(i, false), velocity, pressure);
        }
        moving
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
            610.,
            490. + 138. * self.mixer.value.max(0.),
        )
    }
    pub fn rail(&self, i: usize, layout: Layout, hidden: bool) -> Rect {
        let p = self.panel(layout, hidden);
        if i < 2 {
            Rect::new(p.x + 59., p.y + 256. + i as f32 * 94., RAIL_WIDTH[i], 10.)
        } else {
            Rect::new(
                p.x + 212.,
                p.y + 476. + (i - 2) as f32 * 46.,
                RAIL_WIDTH[i],
                7.,
            )
        }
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

    // Rails are plain ink. The *next* optical pass reads them, including
    // both sides of the color transition underneath the moving thumb.
    fn thumb(&self, c: &mut Canvas, scene: &mut Scene, rect: Rect, drop: &Droplet, color: Ink) {
        if !self.layered {
            c.thumb(rect, color);
            return;
        }
        let mut m = self.material();
        m.depth = m.depth.min(rect.height * 0.47);
        m.shadow.offset_y = 3.;
        m.shadow.blur = 7.;
        m.shadow.opacity = 0.34;
        scene.add(drop.apply(Glass::new(rect).material(m)));
    }

    fn level(&mut self, i: usize, c: &mut Canvas, thumbs: &mut Scene, opacity: f32) {
        let rail = self.quick.rail(i, self.layout, self.hidden);
        let y = rail.center().y;
        let level = self.quick.levels[i];
        let value = level.value.clamp(0., 1.);
        let app = i >= 2;
        let selected = self.focus.is_none() && self.quick.selected == Hit::Level(i);
        let color = Ink(COLORS[i], opacity);
        let label = ["Яркость", "Громкость", "Музыка", "Браузер", "Чат"][i];
        let symbol = ["sun", "volume", "play", "web", "chat"][i];
        let x = self.quick.panel(self.layout, self.hidden).x;
        let baseline = if app { y } else { y - 33. };
        if app {
            c.fill(
                box_at(x + 65., y, 31., 31.),
                11.,
                Ink(color.0, opacity * 0.14),
            );
        }
        icon(
            c,
            symbol,
            x + 65.,
            baseline,
            if app { 20. } else { 25. },
            color,
        );
        let font = if app { 17. } else { 20. };
        c.text(
            label,
            [x + 94., baseline - 1.],
            font,
            Ink(WHITE.0, opacity),
            true,
            0.,
        );
        c.text(
            &format!("{:.0} %", value * 100.),
            [x + 557., baseline - 1.],
            font,
            color,
            true,
            1.,
        );
        c.fill(rail, 5., Ink(0xbfd9f8, 0.22 * opacity));
        if value > 0. {
            c.fill(
                Rect {
                    width: rail.width * value,
                    ..rail
                },
                5.,
                color,
            );
        }
        let size = knob_size(i, selected) * opacity;
        let h = size.y;
        let thumb = box_at(rail.x + rail.width * value, y, size.x, h);
        self.thumb(c, thumbs, thumb, &self.quick.knobs[i], color);
        if !app || self.quick.open() && opacity > 0.8 {
            self.targets.push((
                box_at(rail.center().x, y, rail.width + h * 1.7, h + 12.),
                Hit::Level(i),
            ));
        }
    }

    fn tile(&mut self, i: usize, f: &mut Drawing, thumbs: &mut Scene, r: Rect) {
        let t = self.quick.tiles[i];
        let on = t.value.clamp(0., 1.);
        let color = [MINT.0, 0xa2d5ff, 0xffda91][i];
        let c = &mut f.ink;
        f.underlay.fill(r, 23., Ink(0x051736, 0.26));
        f.underlay.fill(r, 23., Ink(color, 0.13 * on));
        if self.layered {
            plate(&mut f.accents, r, 23., false);
        }
        let y = r.y + 31.;
        let x = r.x + r.width - 44.;
        let ink = if t.target > 0. { Ink(color, 1.) } else { SOFT };
        icon(c, ["wifi", "bluetooth", "hdr"][i], r.x + 34., y, 28., ink);
        let track = box_at(x, y, 49., 23.);
        c.fill(track, 12., Ink(0x061126, 0.72));
        c.fill(track, 12., Ink(color, 0.92 * on));
        let thumb = box_at(
            x + TILE_TRAVEL * (t.value - 0.5),
            y,
            TILE_SIZE.x,
            TILE_SIZE.y,
        );
        self.thumb(c, thumbs, thumb, &self.quick.switches[i], WHITE);
        c.text(
            ["Wi-Fi", "Bluetooth", "HDR"][i],
            [r.x + 21., r.y + 74.],
            19.,
            WHITE,
            true,
            0.,
        );
        self.targets.push((r, Hit::Tile(i)));
    }

    fn mixer(&mut self, r: Rect, c: &mut Canvas, thumbs: &mut Scene) {
        let q = &self.quick;
        let progress = q.mixer.value.clamp(0., 1.);
        let y = r.y + 32.;
        let a = r.x + r.width - 39.;
        let direction = 1. - 2. * progress;
        icon(c, "panel", r.x + 37., y, 23., MINT);
        c.text(
            "Микшер громкости",
            [r.x + 66., y - 1.],
            19.,
            WHITE,
            true,
            0.,
        );
        c.text("3 приложения", [a - 30., y - 1.], 16., SOFT, false, 1.);
        for d in [-1., 1.] {
            c.line(
                [a + d * 6., y - 3. * direction],
                [a, y + 3. * direction],
                2.3,
                MINT,
            );
        }
        let header = Rect { height: 64., ..r };
        self.targets.push((header, Hit::Mixer));
        for i in 2..COLORS.len() {
            let rail = self.quick.rail(i, self.layout, self.hidden);
            let room = r.y + r.height - rail.center().y;
            let opacity = ((room - 16.) / 11.).clamp(0., 1.);
            if opacity < 0.01 {
                continue;
            }
            self.level(i, c, thumbs, opacity);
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
        let mut thumbs = Scene::new();
        thumbs.set_light_angle(self.light.value);
        for i in 0..3 {
            self.tile(
                i,
                f,
                &mut thumbs,
                Rect::new(x + 29. + i as f32 * 188., y + 83., 176., 100.),
            );
        }
        if self.focus.is_none() {
            let marker = self.quick.highlight(p);
            let tint = match self.quick.selected {
                Hit::Level(i) => COLORS[i],
                _ => MINT.0,
            };
            let radius = 23_f32.min(marker.height / 2.);
            f.underlay.fill(marker, radius, Ink(tint, 0.09));
            if self.layered {
                plate(&mut f.accents, marker, radius, true);
            }
            if matches!(self.quick.selected, Hit::Tile(_) | Hit::Mixer) {
                f.ink.outline(marker, radius, 1.3, Ink(MINT.0, 0.76));
            }
        }
        for i in 0..2 {
            self.level(i, &mut f.ink, &mut thumbs, 1.);
        }
        let r = Rect::new(x + 29., y + 397., 552., p.height - 426.);
        let focus = self.focus.is_none() && self.quick.selected == Hit::Mixer;
        f.ink.fill(r, 25., Ink(0x071429, 0.4));
        if !self.layered {
            self.mixer(r, &mut f.ink, &mut thumbs);
            return &mut f.ink;
        }

        // Collapsed header shares the thumb pass. On expansion, lift
        // the mixer over the controls and refract its rails independently.
        if self.quick.mixer.value <= 0.001 {
            let controls = f.push_layer();
            controls.scene = thumbs;
            plate(&mut controls.scene, r, 25., focus);
            self.mixer(r, &mut controls.ink, &mut controls.scene);
            return &mut controls.ink;
        }
        f.push_layer().scene = thumbs;
        let mixer = f.push_layer();
        mixer.scene.set_light_angle(self.light.value);
        plate(&mut mixer.scene, r, 25., focus);
        let mut knobs = Scene::new();
        knobs.set_light_angle(self.light.value);
        self.mixer(r, &mut mixer.ink, &mut knobs);
        if !knobs.is_empty() {
            f.push_layer().scene = knobs;
        }
        &mut f.layers.last_mut().unwrap().ink
    }
}

fn plate(scene: &mut Scene, r: Rect, radius: f32, focus: bool) {
    let mut m = Material::clear();
    m.depth = 17.;
    m.shadow.offset_y = 3.;
    m.shadow.blur = 9.;
    m.specular = if focus { 0.95 } else { 0.54 };
    if focus {
        m.tint = Some(Color::hex(0x8bf6f1).with_alpha(0.055));
    }
    scene.add(Glass::new(r).shape(Shape::Rounded(radius)).material(m));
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
            let frame = lab.draw("DX12");
            let layers = frame.layers[0].scene.layers();
            [layers[3].parts[0].rect, layers[4].parts[0].rect]
        };
        let [brightness, volume] = knobs(&mut lab);
        lab.move_to(volume.center());
        lab.press();
        settle(&mut lab);
        let [other, held] = knobs(&mut lab);
        assert_eq!(other, brightness);
        assert!(held.center().distance(volume.center()) < 0.001);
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
        assert!(!q.advance(dt, None));
        q.activate(Hit::Mixer);
        q.activate(Hit::Tile(2));
        // Matching fractional distances on the two different length rails.
        for i in [0, 2] {
            q.adjust(i, q.levels[i].target - 0.08);
        }
        let strain = |d: &Droplet| d.apply(Glass::new(box_at(0., 0., 40., 25.))).strain();
        let mut difference = 0_f32;
        let mut switch_peak = 0_f32;
        for _ in 0..60 {
            q.advance(dt, None);
            difference = difference.max(strain(&q.knobs[0]).distance(strain(&q.knobs[2])));
            switch_peak = switch_peak.max(strain(&q.switches[2]).length());
            assert_eq!(strain(&q.knobs[1]), Vec2::ZERO);
            assert_eq!(strain(&q.switches[0]), Vec2::ZERO);
        }
        assert!(difference > 0.0001 && switch_peak > 0.0001);
        for _ in 0..480 {
            q.advance(dt, None);
        }
        assert!(!q.advance(dt, None));
        for drop in q.knobs.iter().chain(&q.switches) {
            assert_eq!(strain(drop), Vec2::ZERO);
        }
    }

    #[test]
    fn marker_reverses_without_teleporting() {
        let mut q = Quick::default();
        q.activate(Hit::Tile(2));
        q.advance(0.06, None);
        let y = q.marker[1].value;
        let v = q.marker[1].velocity;
        assert!(y > 133. && y < 338. && v < 0.);
        q.activate(Hit::Level(1));
        q.advance(0., None);
        assert_eq!((q.marker[1].value, q.marker[1].velocity), (y, v));
        for _ in 0..90 {
            q.advance(1. / 60., None);
        }
        assert_eq!(
            q.marker.map(|a| a.value),
            Quick::marker_target(Hit::Level(1))
        );
    }

    #[test]
    fn optical_planes_and_pointer_tracking() {
        let mut lab = Lab::new((720, 450));
        click(&mut lab, Hit::Tab(4));
        settle(&mut lab);
        let frame = lab.draw("DX12");
        assert_eq!(frame.layers.len(), 1);
        assert_eq!(frame.layers[0].scene.layers().len(), 6);
        assert!(!lab.targets.iter().any(|&(_, h)| h == Hit::Level(2)));
        for i in 0..3 {
            let on = lab.quick.tiles[i].target;
            click(&mut lab, Hit::Tile(i));
            assert_eq!(lab.quick.tiles[i].target, 1. - on);
        }
        click(&mut lab, Hit::Mixer);
        settle(&mut lab);
        let frame = lab.draw("DX12");
        assert_eq!(frame.layers.len(), 3);
        assert_eq!(frame.layers[2].scene.layers().len(), 3);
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

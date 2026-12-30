use super::*;
use glass_lab::fluid::Deformation;
const SETTLE: Spring = Spring::new(0.39, 0.31);
pub(super) const FRAMES: usize = 60 * 10;

#[derive(Clone, Copy)]
struct Body {
    x: Animated,
    y: Animated,
    drop: Droplet,
}
impl Body {
    fn new(pos: Vec2) -> Self {
        Self {
            x: Animated::new(pos.x, SETTLE),
            y: Animated::new(pos.y, SETTLE),
            drop: Droplet::default(),
        }
    }
    fn animate(&mut self, pos: Vec2, spring: Spring) {
        self.x.animate_to(pos.x, spring);
        self.y.animate_to(pos.y, spring);
    }
    fn center(&self) -> Vec2 {
        Vec2::new(self.x.value, self.y.value)
    }
    fn step(&mut self, dt: f32, size: Vec2, held: bool) -> bool {
        let moving = self.x.step(dt) | self.y.step(dt);
        let speed = Vec2::new(self.x.velocity, self.y.velocity);
        self.drop
            .step(dt, size, speed, if held { 0.72 } else { 0. })
            || moving
    }
}
struct Grab {
    i: usize,
    at: Vec2,
    offset: Vec2,
    before: Vec2,
    drag: bool,
}

pub(super) struct State {
    parts: [Body; 5],
    cursor: Option<Vec2>,
    grab: Option<Grab>,
    pub(super) time: Option<f32>,
    pub(super) turn: Animated,
}
impl Default for State {
    fn default() -> Self {
        Self {
            parts: ORIGIN.map(Body::new),
            cursor: None,
            grab: None,
            time: None,
            turn: Animated::new(0., SETTLE),
        }
    }
}

fn ease(t: f32) -> f32 {
    let v = t.clamp(0., 1.);
    v * v * v * (10. - 15. * v + 6. * v * v)
}
fn wave(t: f32, a: f32, b: f32, c: f32, d: f32) -> f32 {
    ease((t - a) / (b - a)) - ease((t - c) / (d - c))
}
impl State {
    pub(super) fn positions(&self) -> [Vec2; 5] {
        self.parts.map(|b| b.center())
    }
    pub(super) fn glass(&self, i: usize) -> Glass {
        let b = &self.parts[i];
        let pose = Deformation::default().lerp(b.drop.sample(), 0.74);
        pose.apply(Glass::new(Rect::centered(b.center(), EXTENT[i])))
    }
    fn hit(&self, p: Vec2) -> Option<usize> {
        [HUE, PLUS, BLUE, TOGGLE, BEAD]
            .into_iter()
            .find(|&i| self.glass(i).contains(p))
            .or_else(|| {
                [
                    (TOGGLE, TOGGLE_RAIL),
                    (HUE, Rect::new(1077., 203., 718., 92.)),
                    (BLUE, Rect::new(0., 461., 753., 50.)),
                ]
                .into_iter()
                .find(|(_, r)| Glass::new(*r).contains(p))
                .map(|(i, _)| i)
            })
    }
    fn script(&mut self, t: f32) {
        let sweep = wave(t, 0.30, 1.94, 2.1, 3.8);
        let far = wave(t, 3.45, 4.35, 4.48, 5.5);
        let low = wave(t, 1.24, 2.52, 2.63, 3.8);
        let high = wave(t, 3.55, 4.65, 4.73, 6.18);
        let peel = wave(t, 4.72, 5.77, 6.08, 7.02);
        let fuse = wave(t, 6.76, 7.76, 8.05, 9.23);
        let on = if (0.50..1.45).contains(&t) || (5.98..7.3).contains(&t) {
            615.
        } else {
            680.
        };
        self.parts[TOGGLE].animate(Vec2::new(on, ORIGIN[TOGGLE].y), SETTLE);
        self.parts[HUE].animate(
            Vec2::new(1592. - 428. * sweep + 96. * far, 249.),
            Spring::INTERACTIVE,
        );
        self.parts[BLUE].animate(
            Vec2::new(468. - 303. * low + 154. * high, 486.),
            Spring::INTERACTIVE,
        );
        self.parts[BEAD].animate(
            ORIGIN[BEAD] + Vec2::new(136. * peel - 185. * fuse, -25. * peel + 14. * fuse),
            Spring::INTERACTIVE,
        );
        self.turn
            .animate_to(wave(t, 4.88, 5.54, 8.46, 9.05), Spring::INTERACTIVE);
    }
}
impl Study {
    pub(super) fn resize(&mut self, size: Size) {
        if self.size != size {
            self.cancel();
            self.size = size;
        }
    }
    pub(super) fn guides(&mut self) {
        self.guides = !self.guides;
    }
    pub(super) fn reset(&mut self) {
        self.state = State::default();
        self.guides = true;
    }
    pub(super) fn play(&mut self) {
        self.cancel();
        if self.state.time.take().is_none() {
            self.state.time = Some(0.);
        } else {
            self.state.turn.animate_to(0., SETTLE);
            for (p, xy) in self.state.parts.iter_mut().zip(ORIGIN) {
                p.animate(xy, SETTLE);
            }
        }
    }
    pub(super) fn step(&mut self, dt: f32) -> bool {
        let s = &mut self.state;
        let mut more = s.time.is_some();
        let delta = dt.clamp(0., 0.065);
        if let Some(t) = s.time {
            let time = (t + delta) % (FRAMES as f32 / 60.);
            s.time = Some(time);
            s.script(time);
        }
        more |= s.turn.step(delta);
        for (i, p) in s.parts.iter_mut().enumerate() {
            more |= p.step(delta, EXTENT[i], s.grab.as_ref().is_some_and(|g| g.i == i));
        }
        more
    }
    pub(super) fn pointer(&mut self, point: Option<Vec2>) -> bool {
        let (scale, origin) = self.transform();
        let s = &mut self.state;
        s.cursor = point.map(|v| v / scale - origin);
        let Some(p) = s.cursor else {
            return false;
        };
        if let Some(g) = &mut s.grab {
            g.drag |= p.distance(g.at) > 4.;
            let q = p - g.offset;
            let at = match g.i {
                BLUE => Vec2::new(q.x.clamp(64., 685.), 486.),
                HUE => Vec2::new(q.x.clamp(1123., 1749.), 249.),
                TOGGLE => Vec2::new(q.x.clamp(615., 680.), ORIGIN[TOGGLE].y),
                BEAD => q.clamp(Vec2::new(990., 87.), Vec2::new(1785., 245.)),
                _ => ORIGIN[PLUS],
            };
            s.parts[g.i].animate(at, Spring::INTERACTIVE);
            true
        } else {
            s.hit(p).is_some()
        }
    }
    pub(super) fn press(&mut self) {
        let s = &mut self.state;
        let Some(p) = s.cursor else { return };
        let Some(i) = s.hit(p) else { return };
        if s.grab.is_some() {
            return;
        }
        if i != PLUS && s.time.take().is_some() {
            s.turn.animate_to(0., SETTLE);
            if i != BEAD {
                s.parts[BEAD].animate(ORIGIN[BEAD], SETTLE);
            }
        }
        let in_body = s.glass(i).contains(p);
        let before = s.parts[i].center();
        let offset = if in_body { p - before } else { Vec2::ZERO };
        s.parts[i].drop.set_grip(2. * offset / EXTENT[i]);
        s.grab = Some(Grab {
            i,
            at: p,
            offset,
            before,
            drag: false,
        });
        if !in_body && i != TOGGLE {
            let (scale, origin) = self.transform();
            self.pointer(Some((p + origin) * scale));
        }
    }
    pub(super) fn release(&mut self) {
        let s = &mut self.state;
        let Some(g) = s.grab.take() else { return };
        match g.i {
            PLUS if s.cursor.is_some_and(|p| s.glass(PLUS).contains(p)) => self.play(),
            BEAD => s.parts[BEAD].animate(ORIGIN[BEAD], SETTLE),
            TOGGLE => {
                let on = if g.drag {
                    s.parts[TOGGLE].x.target > 647.5
                } else {
                    g.before.x <= 647.5
                };
                s.parts[TOGGLE].animate(
                    Vec2::new(if on { 680. } else { 615. }, ORIGIN[TOGGLE].y),
                    SETTLE,
                );
            }
            _ => {}
        }
    }
    pub(super) fn cancel(&mut self) {
        if let Some(g) = self.state.grab.take() {
            let dest = if g.i == BEAD { ORIGIN[BEAD] } else { g.before };
            self.state.parts[g.i].animate(dest, SETTLE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transformed_drag_can_be_cancelled() {
        let mut scene = Study::default();
        scene.resize((1280, 720));
        let (scale, offset) = scene.transform();
        let start = (ORIGIN[BLUE] + offset) * scale;
        assert!(scene.pointer(Some(start)));
        scene.press();
        scene.pointer(Some(start + Vec2::X * (150. * scale)));
        assert!((scene.state.parts[BLUE].x.target - 618.).abs() < 0.01);
        scene.step(0.016);
        scene.cancel();
        assert!((scene.state.parts[BLUE].x.target - ORIGIN[BLUE].x).abs() < 0.01);
    }

    #[test]
    fn foreground_slider_wins_over_the_fused_bead() {
        let mut state = State::default();
        state.parts[HUE] = Body::new(Vec2::new(1347., 249.));
        let point = Vec2::new(1347., 195.);
        assert!(state.glass(BEAD).contains(point));
        assert_eq!(state.hit(point), Some(HUE));
    }

    #[test]
    fn demo_loops_back_to_the_starting_pose() {
        let mut scene = Study::default();
        scene.play();
        for _ in 0..FRAMES {
            scene.step(1. / 60.);
        }
        for (center, original) in scene.state.positions().into_iter().zip(ORIGIN) {
            assert!(center.distance(original) < 0.25, "{center} vs {original}");
        }
    }
}

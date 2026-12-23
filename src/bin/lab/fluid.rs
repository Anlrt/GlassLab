//! Damped shape modes and momentum exchange in the interactive droplet scenes.
use glass_lab::optics::{Animated, Vec2};

const SIDES: [(Vec2, f32); 2] = [(Vec2::new(-204., 34.), 84.), (Vec2::new(198., -47.), 75.)];
const RADIUS: f32 = 108.;
pub const SPACING: f32 = 54.;

// A traceless symmetric strain has components (s cos 2θ, s sin 2θ).
// Reversing travel preserves the stretch axis. Interpolating these components
// also avoids angle wrapping and division by a vanishing speed at rest.
fn axis(n: Vec2) -> Vec2 {
    Vec2::new(n.x * n.x - n.y * n.y, 2. * n.x * n.y)
}

fn stretch(v: Vec2) -> Vec2 {
    let speed = v.length();
    axis(v / speed.max(1.)) * (0.22 * speed / speed.hypot(820.))
}

fn smooth(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[derive(Default)]
struct Mode {
    value: Vec2,
    speed: Vec2,
}

impl Mode {
    // Closed-form response around a constant target during one contact step.
    // The decay and damped frequency are in inverse seconds.
    fn follow(&mut self, goal: Vec2, dt: f32, decay: f32, frequency: f32, tolerance: f32) -> bool {
        let x = self.value - goal;
        if x.length_squared() < tolerance * tolerance
            && self.speed.length_squared() < (tolerance * frequency).powi(2)
        {
            self.value = goal;
            self.speed = Vec2::ZERO;
            return false;
        }
        let (s, c) = (frequency * dt).sin_cos();
        let e = (-decay * dt).exp();
        let y = (self.speed + decay * x) / frequency;
        self.value = goal + (c * x + s * y) * e;
        self.speed = (c * self.speed - s * (frequency * x + decay * y)) * e;
        true
    }
}

#[derive(Default)]
struct Drop {
    offset: Mode,
    strain: Mode,
}

#[derive(Default)]
pub struct Fluid {
    lens: Drop,
    sides: [Drop; 2],
}

impl Fluid {
    pub fn strain(&self) -> Vec2 {
        self.lens.strain.value.clamp_length_max(0.30)
    }

    pub fn offset(&self) -> Vec2 {
        self.lens.offset.value
    }

    pub fn satellites(&self, merge: f32) -> [(Vec2, f32, Vec2); 2] {
        std::array::from_fn(|i| {
            let (anchor, r) = SIDES[i];
            let side = &self.sides[i];
            (
                (anchor + side.offset.value) * merge,
                r * merge,
                side.strain.value,
            )
        })
    }

    // The independent drops have fixed area under the reciprocal principal
    // stretches. When a smaller one disappears into the central drop, return
    // its covered area to the lens instead of letting it vanish. This uses a
    // smooth approximation of the overlapping disk fraction before necking.
    pub fn diameter(&self, merge: f32, relative: Vec2) -> f32 {
        if merge <= 0. {
            return 302.;
        }
        let sides = self.satellites(merge);
        let free = 151. + (RADIUS - 151.) * merge;
        let mut radius = free;
        for _ in 0..3 {
            let mut area = free * free;
            for (p, r, _) in sides {
                let depth = radius + r - p.distance(relative);
                area += r * r * smooth(depth / (2. * r));
            }
            radius = area.sqrt();
        }
        radius * 2.
    }

    pub fn advance(
        &mut self,
        dt: f32,
        lens: &mut [Animated; 2],
        merge: &mut Animated,
        center: Vec2,
    ) -> bool {
        if !dt.is_finite() || dt <= 0. {
            return true;
        }
        // Sample the pointer spring at most 1/240 s apart during interaction.
        // A fast flick can cross the entire neck in a single displayed frame.
        let steps = (dt * 240.).ceil().clamp(1., 96.) as usize;
        let h = dt / steps as f32;
        let mut moving = false;
        for _ in 0..steps {
            let old = Vec2::new(lens[0].value, lens[1].value);
            moving = lens[0].step(h) | lens[1].step(h) | merge.step(h);
            let now = Vec2::new(lens[0].value, lens[1].value);
            let velocity = ((now - old) / h).clamp_length_max(3200.);
            moving |= self.contact(now - center, velocity, merge.value, h);
        }
        moving
    }

    fn contact(&mut self, relative: Vec2, velocity: Vec2, merge: f32, dt: f32) -> bool {
        let mut strain = stretch(velocity);
        let mut recoil = Vec2::ZERO;
        let mut moving = false;
        let visible = smooth((merge - 0.55) / 0.45);
        for (side, (anchor, radius)) in self.sides.iter_mut().zip(SIDES) {
            let delta = anchor + side.offset.value - relative - self.lens.offset.value;
            let normal = delta / delta.length().max(1.);
            let gap = delta.length() - RADIUS - radius;
            // Exchange momentum across a soft band centred on the neck's
            // separation threshold. An elongated neck pulls back as it breaks.
            let bond = visible * smooth(1. - gap / SPACING);
            let neck = bond * smooth(1. + gap / radius);
            let flow = (velocity - side.offset.speed * 0.3).clamp_length_max(1000.);
            let pull = flow * (0.038 * bond) - normal * (5. * neck);
            let ratio = (radius / RADIUS).powi(2);
            // k/m = decay² + frequency². Scale the reaction by the relative
            // mass and the ratio of the two springs' squared frequencies.
            recoil -= pull * (ratio * (325. / 628.));
            let extension = neck * (0.06 - 0.00015 * flow.dot(normal));
            let wave = axis(normal) * extension;
            strain += wave * ratio * 0.52;
            moving |= side.offset.follow(pull, dt, 10., 15., 0.002);
            moving |= side
                .strain
                .follow(stretch(side.offset.speed) + wave, dt, 11., 23., 0.00004);
        }
        moving |= self.lens.offset.follow(recoil, dt, 12., 22., 0.002);
        moving |= self.lens.strain.follow(strain, dt, 12., 26., 0.00004);
        moving
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fully_absorbed_drop_returns_its_area_to_the_lens() {
        let fluid = Fluid::default();
        assert_eq!(fluid.diameter(1., Vec2::ZERO), 2. * RADIUS);
        for (center, radius) in SIDES {
            let merged = fluid.diameter(1., center) * 0.5;
            assert!((merged - RADIUS.hypot(radius)).abs() < 0.001);
        }
    }
}

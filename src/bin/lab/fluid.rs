//! Damped shape modes and momentum exchange in the interactive droplet scenes.
use super::model::TRAVEL;
use glass_lab::optics::{Animated, Glass, Rect, Vec2};

const SIDES: [(Vec2, f32); 2] = [(Vec2::new(-204., 34.), 84.), (Vec2::new(198., -47.), 75.)];
const RADIUS: f32 = 108.;
pub const SPACING: f32 = 54.;

// A traceless symmetric strain has components (s cos 2θ, s sin 2θ).
// Reversing travel preserves the stretch axis. Interpolating these components
// also avoids angle wrapping and division by a vanishing speed at rest.
fn axis(n: Vec2) -> Vec2 {
    Vec2::new(n.x * n.x - n.y * n.y, 2. * n.x * n.y)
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
    flow: Mode,
}

impl Drop {
    fn reshape(&mut self, velocity: Vec2, neck: Vec2, dt: f32) -> bool {
        let speed = velocity.length();
        let direction = velocity / speed.max(1.);
        let amount = speed / speed.hypot(820.);
        // The signed mode fills the leading shoulder, then relaxes quickly.
        // The even mode can still compress and rebound across the old axis.
        // Its peaks are ~79 ms apart, each about a third of the previous one.
        let strain = axis(direction) * (0.088 * amount) + neck;
        let flow = direction * (0.19 * amount);
        self.strain.follow(strain, dt, 14., 40., 0.00035)
            | self.flow.follow(flow, dt, 31., 40., 0.0005)
    }

    fn strain(&self) -> Vec2 {
        self.strain.value.clamp_length_max(0.125)
    }
}

#[derive(Default)]
pub struct Fluid {
    lens: Drop,
    sides: [Drop; 2],
    thumb: Drop,
}

impl Fluid {
    pub fn surface(&self, glass: Glass, menu: f32, slide: f32) -> Glass {
        // Keep the text panel straight. The thumb takes over as the glass
        // attaches to its rail, with a shorter trailing edge than a free drop.
        let strain = self.lens.strain() * (1. - 0.70 * menu);
        let flow = self.lens.flow.value * (1. - menu).powi(2);
        glass
            .deform(strain.lerp(self.thumb.strain() * 0.75, slide))
            .flow(flow.lerp(self.thumb.flow.value * 0.75, slide))
    }

    pub fn offset(&self) -> Vec2 {
        self.lens.offset.value
    }

    pub fn satellites(&self, merge: f32, center: Vec2) -> [Glass; 2] {
        std::array::from_fn(|i| {
            let (anchor, r) = SIDES[i];
            let side = &self.sides[i];
            let p = center + (anchor + side.offset.value) * merge;
            Glass::new(Rect::centered(p, Vec2::splat(2. * r * merge)))
                .deform(side.strain())
                .flow(side.flow.value)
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
        let sides = self.satellites(merge, Vec2::ZERO);
        let free = 151. + (RADIUS - 151.) * merge;
        let mut radius = free;
        for _ in 0..3 {
            let mut area = free * free;
            for side in &sides {
                let r = side.rect.width * 0.5;
                let depth = radius + r - side.rect.center().distance(relative);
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
        switch: &mut Animated,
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
            let old_switch = switch.value;
            moving = lens[0].step(h) | lens[1].step(h) | merge.step(h) | switch.step(h);
            let now = Vec2::new(lens[0].value, lens[1].value);
            let velocity = ((now - old) / h).clamp_length_max(3200.);
            let thumb_speed = (switch.value - old_switch) * (2. * TRAVEL) / h;
            moving |= self
                .thumb
                .reshape(Vec2::new(thumb_speed, 0.), Vec2::ZERO, h);
            moving |= self.contact(now - center, velocity, merge.value, h);
        }
        moving
    }

    fn contact(&mut self, relative: Vec2, velocity: Vec2, merge: f32, dt: f32) -> bool {
        let mut strain = Vec2::ZERO;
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
            let flow = (velocity - side.offset.speed * 0.22).clamp_length_max(1000.);
            let pull = flow * (0.023 * bond) - normal * (5. * neck);
            let ratio = (radius / RADIUS).powi(2);
            // Preserve the resting contact position independently of the
            // two springs' new settling times. The central drop is stiffer.
            const RELATIVE_COMPLIANCE: f32 = 325. / 628.;
            recoil -= pull * (ratio * RELATIVE_COMPLIANCE);
            let extension = neck * (0.06 - 0.000085 * flow.dot(normal));
            let wave = axis(normal) * extension;
            strain += wave * ratio * 0.52;
            moving |= side.offset.follow(pull, dt, 14., 31., 0.01);
            moving |= side.reshape(side.offset.speed, wave, dt);
        }
        moving |= self.lens.offset.follow(recoil, dt, 16., 42., 0.01);
        moving |= self.lens.reshape(velocity, strain, dt);
        moving
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_small_rebounds_after_a_stop_at_different_refresh_rates() {
        for hz in [60, 120, 144, 165, 240] {
            let dt = 1. / hz as f32;
            let mut drop = Drop::default();
            for _ in 0..hz {
                drop.reshape(Vec2::new(1800., 0.), Vec2::ZERO, dt);
            }
            assert!((0.07..0.09).contains(&drop.strain().x));
            assert!(drop.flow.value.x > 0.15);
            let mut peaks = [0_f32; 3];
            for i in 1..=hz / 2 {
                let moving = drop.reshape(Vec2::ZERO, Vec2::ZERO, dt);
                let t = i as f32 * dt;
                let x = drop.strain().x;
                if t < 0.13 {
                    peaks[0] = peaks[0].max(-x);
                } else if t < 0.20 {
                    peaks[1] = peaks[1].max(x);
                } else {
                    peaks[2] = peaks[2].max(x.abs());
                }
                if t > 0.44 {
                    assert!(!moving, "still requesting frames at {hz} Hz");
                }
            }
            assert!((0.02..0.03).contains(&peaks[0]));
            assert!((0.27..0.38).contains(&(peaks[1] / peaks[0])));
            assert!(peaks[2] * 151. < 0.5);
            assert_eq!(drop.flow.value, Vec2::ZERO);
            assert_eq!(drop.strain(), Vec2::ZERO);
        }
    }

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

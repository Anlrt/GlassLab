//! Window-independent motion for draggable glass and groups of merging drops.
//!
//! Use logical points and seconds. Advance state once per simulation step,
//! then sample as often as needed for drawing and hit testing. No wall clock,
//! graphics device or input backend is involved.
//!
//! ```
//! use glass_lab::{fluid::Droplet, optics::{Glass, Rect, Vec2}};
//! let mut drop = Droplet::default();
//! let rect = Rect::new(0., 0., 64., 40.);
//! let moving = drop.step(1. / 60., Vec2::new(64., 40.), Vec2::X * 330., 1.);
//! let glass = drop.apply(Glass::new(rect));
//! assert!(moving && glass.contains(rect.center()));
//! ```

use crate::optics::{Animated, Glass, Rect, Shape, Spring, Vec2};
use serde::{Deserialize, Serialize};

/// Portable response settings, separate from the optical material profile.
/// Each factor defaults to 1. Applying a profile clamps inertia and press
/// to 0..=2, damping to 0.65..=2. Non-finite factors use the default.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MotionProfile {
    /// Amount of directional stretching and lag.
    pub inertia: f32,
    /// Higher values absorb the rebound more quickly.
    pub damping: f32,
    /// Expansion and deformation under pressure.
    pub press: f32,
}

impl Default for MotionProfile {
    fn default() -> Self {
        Self {
            inertia: 1.,
            damping: 1.,
            press: 1.,
        }
    }
}

/// Subdivide a frame for continuous input and contact. Sample the target and
/// advance its springs *inside* the loop. The step sum equals the elapsed
/// time up to 400 ms. Longer suspensions are capped to bound catch-up work.
/// Zero, negative and non-finite times yield no steps.
pub fn substeps(seconds: f32) -> impl ExactSizeIterator<Item = f32> {
    let dt = if seconds.is_finite() {
        seconds.clamp(0., 0.4)
    } else {
        0.
    };
    let count = (dt * 240.).ceil() as usize;
    let h = dt / count.max(1) as f32;
    (0..count).map(move |_| h)
}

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

#[derive(Clone, Copy, Debug, Default, PartialEq)]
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

// Both modes follow x'' + 2d x' + k x = k (goal + kick exp(-a t)).
// The four homogeneous coefficients advance offset and speed. Subtract
// b exp(-a t), apply the homogeneous solution, then restore its tail.
// Factoring the kick out here lets both vector axes share the same solve.
#[derive(Clone, Copy)]
struct Kernel {
    position: f32,
    travel: f32,
    velocity: f32,
    drag: f32,
    impulse: f32,
    impulse_speed: f32,
    tail: f32,
    stiffness: f32,
}

impl Kernel {
    fn new(h: f32, decay: f32, sin: f32, cos: f32, tail: f32) -> Self {
        let w = Response::FREQUENCY;
        let a = Response::DRIVE;
        let stiffness = decay * decay + w * w;
        let e = (-decay * h).exp();
        let travel = e * sin / w;
        let velocity = -stiffness * travel;
        let position = e * cos + decay * travel;
        let drag = e * cos - decay * travel;
        let b = stiffness / ((decay - a).powi(2) + w * w);
        Self {
            position,
            travel,
            velocity,
            drag,
            impulse: b * (tail - position + a * travel),
            impulse_speed: b * (a * (drag - tail) - velocity),
            tail: b * tail,
            stiffness,
        }
    }

    #[inline]
    fn apply(&self, mode: &mut Mode, goal: Vec2, kick: Vec2, tolerance: f32) -> bool {
        if mode.value == goal && mode.speed == Vec2::ZERO && kick == Vec2::ZERO {
            return false;
        }
        let x = mode.value - goal;
        let offset = x * self.position + mode.speed * self.travel + kick * self.impulse;
        let speed = x * self.velocity + mode.speed * self.drag + kick * self.impulse_speed;

        // A zero crossing can still have high kinetic energy. Wait out
        // the driving term as well before snapping to equilibrium.
        let limit = tolerance * tolerance;
        if offset.length_squared() * self.stiffness + speed.length_squared()
            <= limit * self.stiffness
            && kick.length_squared() * self.tail * self.tail <= limit * 0.01
        {
            mode.value = goal;
            mode.speed = Vec2::ZERO;
            return false;
        }
        mode.value = goal + offset;
        mode.speed = speed;
        true
    }
}

#[derive(Clone, Copy)]
struct Response {
    tail: f32,
    strain: Kernel,
    flow: Kernel,
}
impl Response {
    const DRIVE: f32 = 48.;
    const FREQUENCY: f32 = 40.;

    fn new(h: f32, damping: f32) -> Self {
        let (sin, cos) = (Self::FREQUENCY * h).sin_cos();
        let tail = (-Self::DRIVE * h).exp();
        Self {
            tail,
            strain: Kernel::new(h, 14. * damping, sin, cos, tail),
            flow: Kernel::new(h, 31. * damping, sin, cos, tail),
        }
    }

    #[inline]
    fn for_step(h: f32, damping: f32) -> Self {
        // Consecutive substeps and peer controls often share their exact
        // normalized time and damping. Only coefficients are cached. Never
        // retain a control, round a time interval or share state across threads.
        thread_local! {
            static LAST: std::cell::Cell<Option<(f32,f32,Response)>> = const { std::cell::Cell::new(None) };
        }
        LAST.with(|slot| {
            if let Some((dt, d, value)) = slot.get()
                && h == dt
                && damping == d
            {
                return value;
            }
            let value = Self::new(h, damping);
            slot.set(Some((h, damping, value)));
            value
        })
    }
}

/// A shape snapshot. Scale is applied around the rest rectangle's center.
/// Strain and flow use the same coordinates as [Glass::deform] and [Glass::flow].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Deformation {
    pub strain: Vec2,
    pub flow: Vec2,
    pub scale: f32,
}
impl Default for Deformation {
    fn default() -> Self {
        Self {
            strain: Vec2::ZERO,
            flow: Vec2::ZERO,
            scale: 1.,
        }
    }
}

impl Deformation {
    /// Apply to *rest* geometry, not to the result of the preceding frame.
    pub fn apply(self, mut glass: Glass) -> Glass {
        if self.scale != 1. && self.scale.is_finite() && self.scale > 0. {
            let r = glass.rect;
            glass.rect = Rect::centered(r.center(), Vec2::new(r.width, r.height) * self.scale);
            if let Shape::Rounded(ref mut corner) = glass.shape {
                *corner *= self.scale;
            }
        }
        glass.deform(self.strain).flow(self.flow)
    }

    /// Interpolate between two shapes when a control changes role.
    pub fn lerp(self, other: Self, t: f32) -> Self {
        Self {
            strain: self.strain.lerp(other.strain, t),
            flow: self.flow.lerp(other.flow, t),
            scale: self.scale + (other.scale - self.scale) * t,
        }
    }
}

/// Motion of one glass control. Input position belongs to the host. This
/// changes the shape without displacing the pointer or the control's anchor.
#[derive(Clone, Copy, Debug)]
pub struct Droplet {
    profile: MotionProfile,
    grip: Vec2,
    strain: Mode,
    flow: Mode,
    pressure: Animated,
    drive: Vec2,
    resting: bool,
}

impl Default for Droplet {
    fn default() -> Self {
        Self {
            profile: MotionProfile::default(),
            grip: Vec2::ZERO,
            strain: Mode::default(),
            flow: Mode::default(),
            pressure: Animated::new(0., Spring::SNAPPY),
            drive: Vec2::ZERO,
            resting: true,
        }
    }
}

impl Droplet {
    /// Change the response without resetting position or velocity.
    pub fn set_profile(&mut self, profile: MotionProfile) {
        let factor = |v: f32, min: f32| if v.is_finite() { v.clamp(min, 2.) } else { 1. };
        self.profile = MotionProfile {
            inertia: factor(profile.inertia, 0.),
            damping: factor(profile.damping, 0.65),
            press: factor(profile.press, 0.),
        };
    }

    /// Local press point in units of half the resting size. A centered
    /// press expands evenly. A grip near a rim also loads the surface
    /// along that direction. Set once on pointer down, then pass pressure
    /// to [Self::step]. Zero pressure releases the shape continuously.
    pub fn set_grip(&mut self, point: Vec2) {
        self.grip = if point.is_finite() {
            point.clamp_length_max(1.)
        } else {
            Vec2::ZERO
        };
    }

    /// Velocity is in points/s and pressure in 0..=1. Use 1 for a held
    /// button, 0 to release. Returns whether to request another frame with
    /// unchanged input. Bad samples are ignored without changing the state.
    pub fn step(&mut self, dt: f32, size: Vec2, velocity: Vec2, pressure: f32) -> bool {
        if self.resting && velocity == Vec2::ZERO && pressure == 0. {
            return false;
        }
        if !size.is_finite()
            || size.min_element() <= 0.
            || !velocity.is_finite()
            || !pressure.is_finite()
        {
            return false;
        }
        // The inputs are constant over this call. Solve once even on a
        // delayed frame. Cluster contacts still resample geometry in substeps.
        if !dt.is_finite() || dt <= 0. {
            return false;
        }
        self.advance(dt.min(0.4), size, velocity, pressure, Vec2::ZERO)
    }

    fn advance(&mut self, dt: f32, size: Vec2, velocity: Vec2, pressure: f32, neck: Vec2) -> bool {
        let unloaded = velocity == Vec2::ZERO && pressure == 0. && neck == Vec2::ZERO;
        if unloaded && self.resting {
            return false;
        }
        // A short, slim handle damps faster and stretches less than a free
        // lens. Use the resting size so the feedback cannot amplify itself.
        let short = size.min_element();
        let aspect = short / size.max_element();
        let mass = (short / 302.).clamp(0.06, 1.6).sqrt();
        let period = mass.sqrt() * (0.84 + 0.16 * aspect);
        let compliance = (0.38 + 0.62 * mass) * (0.68 + 0.32 * aspect) * self.profile.inertia;
        let velocity = velocity.clamp(Vec2::splat(-1e6), Vec2::splat(1e6));
        let speed = velocity.length();
        let direction = velocity / speed.max(1.);
        let load = speed / speed.hypot(820. * mass.max(0.4));
        let drive = direction * load;
        // A short velocity history gives acceleration and braking a sign
        // without differentiating noisy pointer positions. Reverse the shear
        // quickly but let the even stretch compress and rebound.
        let change = drive - self.drive;
        let h = dt / period;
        let response = Response::for_step(h, self.profile.damping);
        self.drive = drive - change * response.tail;
        if (self.drive - drive).length_squared() < 1e-8 {
            self.drive = drive;
        }
        let force = pressure.clamp(0., 1.) * self.profile.press;
        let stretch = axis(direction) * (load * compliance);
        let strain = stretch * 0.082 + neck + axis(self.grip) * (0.026 * force);
        let kick = stretch * 0.014;
        let decay = 14. * self.profile.damping;
        let acceleration = change.dot(direction);
        // Only a fast reversal can hit the acceleration limit. Integrate
        // the plateau up to its exact end, then the remaining impulse.
        let deforming = if acceleration <= 1. {
            response
                .strain
                .apply(&mut self.strain, strain, kick * acceleration, 0.00035)
        } else if acceleration * response.tail >= 1. {
            response
                .strain
                .apply(&mut self.strain, strain + kick, Vec2::ZERO, 0.00035)
        } else {
            let hold = (acceleration.ln() / Response::DRIVE).min(h);
            self.strain
                .follow(strain + kick, hold, decay, Response::FREQUENCY, 0.00035);
            Response::new(h - hold, self.profile.damping).strain.apply(
                &mut self.strain,
                strain,
                kick,
                0.00035,
            )
        };
        let flow = drive * (0.178 * compliance) - self.grip * (0.064 * force);
        let pressure_scale = 0.036 + (1. - mass) * 0.042;
        self.pressure.animate_to(
            force * pressure_scale,
            Spring::new(
                0.30 * period,
                (if pressure > 0. { 0.24 } else { 0.59 }) / self.profile.damping,
            ),
        );
        let moving = deforming
            | response
                .flow
                .apply(&mut self.flow, flow, change * (0.018 * compliance), 0.0005)
            | self.pressure.step(dt)
            | (self.drive != drive);
        // A held control can settle under load. Only skip future steps after
        // every mode, including the last impulse from braking, reaches zero.
        self.resting =
            unloaded && !moving && self.strain.value == Vec2::ZERO && self.flow.value == Vec2::ZERO;
        moving
    }

    pub fn sample(&self) -> Deformation {
        Deformation {
            strain: self.strain.value.clamp_length_max(0.125),
            flow: self.flow.value.clamp_length_max(0.22),
            scale: 1. + self.pressure.value,
        }
    }

    pub fn apply(&self, glass: Glass) -> Glass {
        self.sample().apply(glass)
    }
}

/// A driven circular drop and N anchored neighbours. Offsets and velocities
/// are relative to a common origin, so moving a window does not excite them.
/// Only the central drop exchanges momentum with the neighbours.
#[derive(Clone, Debug)]
pub struct Cluster<const N: usize> {
    anchors: [(Vec2, f32); N],
    spacing: f32,
    center: Droplet,
    recoil: Mode,
    sides: [(Droplet, Mode); N],
    detached: bool,
}

impl<const N: usize> Cluster<N> {
    /// Pass the same positive spacing to [crate::optics::Scene::add_container].
    /// Each anchor is a resting offset and a radius in logical points.
    /// Returns None for invalid geometry.
    pub fn new(spacing: f32, anchors: [(Vec2, f32); N]) -> Option<Self> {
        if !(0.001..=512.).contains(&spacing)
            || anchors
                .iter()
                .any(|(p, r)| !p.is_finite() || !r.is_finite() || *r <= 0.)
        {
            return None;
        }
        Some(Self {
            anchors,
            spacing,
            center: Droplet::default(),
            recoil: Mode::default(),
            sides: [(Droplet::default(), Mode::default()); N],
            detached: true,
        })
    }

    /// Adjust the central drop and each neighbour without resetting motion.
    pub fn set_profile(&mut self, profile: MotionProfile) {
        self.center.set_profile(profile);
        for (drop, _) in &mut self.sides {
            drop.set_profile(profile);
        }
    }

    /// Set the local grab point of the central drop. See [Droplet::set_grip].
    pub fn set_grip(&mut self, point: Vec2) {
        self.center.set_grip(point);
    }

    /// Position is relative to the group origin before adding the elastic offset.
    /// Use the free radius (without absorbed neighbours). Spread scales the
    /// satellites' anchors and radii during a transition into the group.
    pub fn step(
        &mut self,
        dt: f32,
        radius: f32,
        position: Vec2,
        velocity: Vec2,
        spread: f32,
        pressure: f32,
    ) -> bool {
        if !radius.is_finite()
            || radius <= 0.
            || !position.is_finite()
            || !velocity.is_finite()
            || !spread.is_finite()
            || !pressure.is_finite()
        {
            return false;
        }
        // Below the contact threshold a settled group behaves exactly like
        // the central drop. Keep advancing any residual satellite motion.
        if spread <= 0.55 && self.detached {
            return self
                .center
                .step(dt, Vec2::splat(2. * radius), velocity, pressure);
        }
        if dt > 0. && dt <= 1. / 240. {
            return self.advance(
                dt,
                radius,
                position,
                velocity,
                spread.clamp(0., 1.2),
                pressure,
            );
        }
        let mut moving = false;
        let mut steps = substeps(dt);
        while let Some(h) = steps.next() {
            let at = position - velocity * (steps.len() as f32 * h);
            moving = self.advance(h, radius, at, velocity, spread.clamp(0., 1.2), pressure);
        }
        moving
    }

    fn advance(
        &mut self,
        h: f32,
        radius: f32,
        position: Vec2,
        velocity: Vec2,
        spread: f32,
        pressure: f32,
    ) -> bool {
        let mut strain = Vec2::ZERO;
        let mut recoil = Vec2::ZERO;
        let mut moving = false;
        let visible = smooth((spread - 0.55) / 0.45);
        let spacing = self.spacing;
        for ((side, offset), &(anchor, r)) in self.sides.iter_mut().zip(&self.anchors) {
            let delta = (anchor + offset.value) * spread - position - self.recoil.value;
            let distance = delta.length();
            let normal = delta / distance.max(1.);
            let gap = distance - radius - r * spread;
            // For a smooth union with blend width k, the gap at the
            // saddle is k/2. Tangential motion transfers less momentum
            // than a head-on impact. Release the stretched neck gradually.
            let bond = visible * smooth(1. - gap / spacing);
            let neck = bond * smooth(1. + gap / r);
            let relative = (velocity + self.recoil.speed - offset.speed).clamp_length_max(1050.);
            let approach = relative.dot(normal);
            let transferred = relative * 0.64 + normal * (approach * 0.36);
            let ratio = (r * spread / radius).min(2.).powi(2);
            let impulse = (transferred * (0.029 * bond) - normal * (spacing * 0.095 * neck))
                * (1.45 / (1. + ratio));
            // Match initial and opposite forces for the two different
            // anchor springs. The squared natural frequency is d² + w².
            const COMPLIANCE: f32 = (14. * 14. + 31. * 31.) / (16. * 16. + 42. * 42.);
            recoil -= impulse * (ratio * COMPLIANCE);
            let wave = axis(normal) * (neck * (0.052 - 0.000098 * approach));
            strain += wave * (ratio * COMPLIANCE);
            moving |= offset.follow(impulse, h, 14., 31., 0.008);
            moving |= side.advance(h, Vec2::splat(2. * r), offset.speed, 0., wave);
        }
        moving |= self.recoil.follow(recoil, h, 16., 42., 0.008);
        self.detached = visible == 0. && !moving && self.sides.iter().all(|(side, _)| side.resting);
        moving
            | self
                .center
                .advance(h, Vec2::splat(2. * radius), velocity, pressure, strain)
    }

    /// Add this to the driven position before drawing the central drop.
    pub fn offset(&self) -> Vec2 {
        self.recoil.value
    }
    pub fn sample(&self) -> Deformation {
        self.center.sample()
    }
    /// Satellite geometry including elastic offsets and distortion.
    pub fn satellites(&self, spread: f32, origin: Vec2) -> [Glass; N] {
        std::array::from_fn(|i| {
            let (anchor, r) = self.anchors[i];
            let (side, offset) = &self.sides[i];
            let center = origin + (anchor + offset.value) * spread;
            side.apply(Glass::new(Rect::centered(
                center,
                Vec2::splat(2. * r * spread),
            )))
        })
    }

    /// Approximate conservation of projected area as smaller drops enter the
    /// center. The input position includes the elastic offset. Each overlap
    /// is evaluated as a circular segment, before strain and SDF smoothing.
    pub fn merged_radius(&self, free: f32, spread: f32, position: Vec2) -> f32 {
        if spread <= 0. {
            return free;
        }
        let distances: [f32; N] = std::array::from_fn(|i| {
            ((self.anchors[i].0 + self.sides[i].1.value) * spread).distance(position)
        });
        let mut radius = free;
        for _ in 0..5 {
            let mut area = free * free;
            for (&d, &(_, r)) in distances.iter().zip(&self.anchors) {
                area += overlap(radius, r * spread, d);
            }
            let next = area.sqrt();
            if (next - radius).abs() < 0.001 {
                return next;
            }
            radius = next;
        }
        radius
    }
}

// Area shared by two circles divided by pi. Handle concentric and tangent
// circles first so that the general case never divides by zero.
fn overlap(a: f32, b: f32, d: f32) -> f32 {
    if d >= a + b {
        return 0.;
    }
    if d <= (a - b).abs() {
        return a.min(b).powi(2);
    }
    let x = 0.5 * (d + (a - b) * (a + b) / d);
    let y = ((a - x) * (a + x)).max(0.).sqrt();
    let angle = |v: f32| v.clamp(-1., 1.).acos();
    let area = a * a * angle(x / a) + b * b * angle((d - x) / b) - d * y;
    (area / std::f32::consts::PI).clamp(0., a.min(b).powi(2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_response_tracks_both_interval_and_damping() {
        let run = |response: Response| {
            let mut mode = Mode::default();
            response.flow.apply(&mut mode, Vec2::Y, Vec2::X, 0.0005);
            (mode.value, mode.speed)
        };
        let h = 1. / 180.;
        for (dt, damping) in [
            (h, 1.),
            (h, 1.),
            (h, 0.65),
            (h * 2., 0.65),
            (h, 2.),
            (h, 1.),
        ] {
            assert_eq!(
                run(Response::for_step(dt, damping)),
                run(Response::new(dt, damping))
            );
        }
    }

    #[test]
    fn one_frame_and_split_frames_match_through_a_reversal_and_braking() {
        let trace = |diameter: f32, frames: &[f32]| {
            let mut drop = Droplet::default();
            let size = Vec2::splat(diameter);
            drop.set_grip(Vec2::new(0.2, -0.5));
            [
                (Vec2::new(1900., -840.), 1.),
                (Vec2::new(-2500., 930.), 1.),
                (Vec2::ZERO, 0.),
            ]
            .map(|(velocity, pressure)| {
                for &dt in frames {
                    drop.step(dt, size, velocity, pressure);
                }
                drop.sample()
            })
        };
        // Each phase lasts 50 ms, including one irregular display cadence.
        for diameter in [88., 302.] {
            let reference = trace(diameter, &[0.05]);
            for frames in [
                &[1. / 60.; 3][..],
                &[1. / 120.; 6],
                &[1. / 360.; 18],
                &[0.029, 0.004, 0.0115, 0.0055],
            ] {
                for (a, b) in trace(diameter, frames).into_iter().zip(reference) {
                    assert!(a.strain.distance(b.strain) < 0.000002, "{a:?} {b:?}");
                    assert!(a.flow.distance(b.flow) < 0.000002, "{a:?} {b:?}");
                    assert!((a.scale - b.scale).abs() < 0.000002);
                }
            }
        }
    }

    #[test]
    fn braking_settles_after_a_stall_without_a_residual_impulse() {
        let size = Vec2::splat(88.);
        let mut drop = Droplet::default();
        drop.step(0.1, size, Vec2::X * 1500., 1.);
        assert!(drop.sample().flow.x > 0.);
        for dt in [0.4, 5.] {
            let mut state = drop;
            assert!(!state.step(dt, size, Vec2::ZERO, 0.));
            assert_eq!(state.sample(), Deformation::default());
            assert!(!state.step(1. / 120., size, Vec2::ZERO, 0.));
            assert!(state.step(1. / 120., size, -Vec2::X * 980., 1.));
            assert!(state.sample().flow.x < 0.);
        }
    }

    #[test]
    fn detached_drops_settle_before_sleep_and_respond_again_on_contact() {
        let mut group = Cluster::new(48., [(Vec2::new(136., 0.), 60.)]).unwrap();
        let dt = 1. / 120.;
        let step = |group: &mut Cluster<1>, spread| {
            group.step(dt, 75., Vec2::ZERO, Vec2::ZERO, spread, 0.)
        };
        assert!(!step(&mut group, 0.));
        assert!(step(&mut group, 1.));
        for _ in 0..12 {
            step(&mut group, 1.);
        }
        assert_ne!(group.offset(), Vec2::ZERO);
        assert!(step(&mut group, 0.));
        for _ in 0..240 {
            step(&mut group, 0.);
        }
        assert!(group.detached);
        assert!(!step(&mut group, 0.));
        assert_eq!(group.offset(), Vec2::ZERO);
        assert_eq!(group.sample(), Deformation::default());
        assert!(step(&mut group, 1.));
    }
}

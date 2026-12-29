//! Scalar motion in seconds. The solver advances a damped oscillator exactly
//! over a frame, including a frame that spans several display refreshes.

/// A response time and a rebound control. Zero bounce is critically damped.
/// At the requested duration the exponential envelope has decayed by e^-6.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    decay: f32,
    angular: f32,
}

impl Spring {
    pub const SNAPPY: Self = Self::new(0.30, 0.14);
    pub const INTERACTIVE: Self = Self::new(0.11, 0.0);

    /// `duration` is in seconds. `bounce` in 0..=1 controls the damped
    /// frequency, limiting the first overshoot from rest to about 12%.
    pub const fn new(duration: f32, bounce: f32) -> Self {
        let decay = 6.0 / duration.max(0.001).min(60.0);
        let b = bounce.max(0.0).min(1.0);
        // Bias the control toward subtle, visible rebounds at the low end.
        let ratio = 6.0 * b / (1.0 + 3.0 * b);
        Self {
            decay,
            angular: decay * ratio,
        }
    }
}

/// A retargetable scalar. Position and velocity are sampled from the last
/// retarget, avoiding accumulated position rounding near large coordinates.
#[derive(Clone, Copy, Debug)]
pub struct Animated {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    spring: Spring,
    origin: f32,
    initial_speed: f32,
    elapsed: f32,
}

impl Animated {
    pub const fn new(initial: f32, spring: Spring) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
            spring,
            origin: initial,
            initial_speed: 0.0,
            elapsed: 0.0,
        }
    }

    pub fn snap(&mut self, value: f32) {
        *self = Self::new(value, self.spring);
    }

    /// Retarget without a jump in position or speed.
    #[inline]
    pub fn animate_to(&mut self, target: f32, spring: Spring) {
        if !target.is_finite() || (self.target == target && self.spring == spring) {
            return;
        }
        self.origin = self.value;
        self.initial_speed = self.velocity;
        self.target = target;
        self.spring = spring;
        self.elapsed = 0.0;
    }

    pub(crate) fn settled(&self) -> bool {
        self.value == self.target && self.velocity == 0.
    }

    /// Returns whether another frame is needed. A settled animation ends
    /// exactly at its target so callers can stop requesting redraws.
    #[inline]
    pub fn step(&mut self, dt: f32) -> bool {
        if self.settled() {
            return false;
        }
        self.advance(dt)
    }

    fn advance(&mut self, dt: f32) -> bool {
        if !dt.is_finite() || dt <= 0.0 {
            return true;
        }

        self.elapsed += dt;
        let t = self.elapsed;
        let Spring { decay, angular } = self.spring;
        // Beyond this interval even large screen displacements are subpixel.
        if decay * t > 32.0 {
            self.snap(self.target);
            return false;
        }
        // Characteristic roots -decay ± i * angular. At critical damping,
        // sin(angular * t) / angular tends to t.
        let (s, c) = if angular == 0.0 {
            (t, 1.0)
        } else {
            let (sin, cos) = (angular * t).sin_cos();
            (sin / angular, cos)
        };
        let falloff = (-decay * t).exp();
        let displacement = self.origin - self.target;
        let slope = self.initial_speed + decay * displacement;
        let offset = falloff * (displacement * c + slope * s);
        let speed = falloff
            * (self.initial_speed * c - (decay * slope + angular * angular * displacement) * s);

        // A fast drag can cross a new, closer target even with critical
        // damping. Stop at contact for direct manipulation.
        let crossed = angular == 0.0 && displacement * offset < 0.0;
        if crossed || (offset.abs() < 0.0001 && speed.abs() < 0.001) {
            self.snap(self.target);
            false
        } else {
            self.value = self.target + offset;
            self.velocity = speed;
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_rate_independent() {
        for spring in [Spring::INTERACTIVE, Spring::SNAPPY, Spring::new(0.5, 0.8)] {
            let mut reference = Animated::new(15.0, spring);
            reference.animate_to(120.0, spring);
            let mut split = reference;
            reference.step(0.1);
            for _ in 0..12 {
                split.step(1.0 / 120.0);
            }
            assert!((split.value - reference.value).abs() < 0.0001);
            assert!((split.velocity - reference.velocity).abs() < 0.001);
        }
    }

    #[test]
    fn retarget_preserves_momentum_and_converges() {
        let mut a = Animated::new(0.0, Spring::SNAPPY);
        a.animate_to(1.0, Spring::SNAPPY);
        a.step(0.05);
        let sample = (a.value, a.velocity);
        a.animate_to(0.0, Spring::new(0.42, 0.2));
        for dt in [0.0, -0.02, f32::NAN] {
            assert!(a.step(dt));
            assert_eq!(sample, (a.value, a.velocity));
        }
        assert!(a.step(1.0 / 240.0));
        assert!(a.value > sample.0);
        assert!(!a.step(2.0));
        assert_eq!((a.value, a.velocity), (0.0, 0.0));
    }

    #[test]
    fn interaction_stops_at_contact_after_fast_drag() {
        let mut a = Animated::new(0.0, Spring::INTERACTIVE);
        a.animate_to(1000.0, Spring::INTERACTIVE);
        a.step(0.02);
        let stop = a.value + 1.0;
        a.animate_to(stop, Spring::INTERACTIVE);
        assert!(!a.step(1.0 / 120.0));
        assert_eq!((a.value, a.velocity), (stop, 0.0));
    }

    #[test]
    fn rebound_is_subtle_and_bounded() {
        for (bounce, lo, hi) in [(0.21, 1.01, 1.03), (1.0, 1.10, 1.13)] {
            let spring = Spring::new(0.4, bounce);
            let mut a = Animated::new(0.0, spring);
            a.animate_to(1.0, spring);
            a.step(std::f32::consts::PI / spring.angular);
            assert!((lo..hi).contains(&a.value));
        }
    }

    #[test]
    fn settles_at_large_coordinates() {
        let mut a = Animated::new(3710.0, Spring::SNAPPY);
        a.animate_to(3840.0, Spring::SNAPPY);
        for _ in 0..480 {
            a.step(1.0 / 480.0);
        }
        assert!(!a.step(0.0));
        assert_eq!(a.value, 3840.0);
    }
}

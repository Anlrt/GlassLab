//! Continuous motion for a row of equally spaced choices.
//! The host owns the selection and decides when to commit a drag.
use crate::{
    fluid::{Droplet, MotionProfile, substeps},
    optics::{Animated, Spring, Vec2},
};

/// Horizontal indicator motion in segment units. The first center is 0,
/// the next is 1. Input positions use the same coordinates as the output.
///
/// ```
/// use glass_lab::SegmentedMotion;
/// let mut m = SegmentedMotion::new(0);
/// m.grab(0.25);
/// m.drag_to(1.9, 3);
/// assert_eq!(m.release(), Some(2));
/// m.step(1. / 60.);
/// assert!(m.position() > 0.);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct SegmentedMotion {
    position: Animated,
    pressure: Animated,
    surface: Option<Droplet>,
    selection: usize,
    grab_offset: Option<f32>,
}

const SNAP: Spring = Spring::new(0.43, 0.33);

// Use a reference thumb in logical points. One interval is one switch
// throw, so changing the host's layout or DPI won't change the response.
const THUMB: Vec2 = Vec2::new(228., 198.);
const THROW: f32 = 240.;
const LIFT: f32 = 24.;

impl SegmentedMotion {
    /// Start at rest at the given selection.
    pub const fn new(selection: usize) -> Self {
        Self {
            position: Animated::new(selection as f32, SNAP),
            pressure: Animated::new(0., Spring::SNAPPY),
            surface: None,
            selection,
            grab_offset: None,
        }
    }

    /// Retarget from the current position and velocity, ending any drag.
    pub fn select(&mut self, selection: usize) {
        self.grab_offset = None;
        self.selection = selection;
        self.position.animate_to(selection as f32, SNAP);
    }

    /// Capture the current point on the moving indicator without recentering.
    pub fn grab(&mut self, pointer: f32) {
        if pointer.is_finite() {
            self.grab_offset = Some(pointer - self.position.value);
            self.position.snap(self.position.value);
        }
    }

    /// Follow the horizontal pointer, constrained to the available choices.
    pub fn drag_to(&mut self, pointer: f32, count: usize) {
        if let Some(offset) = self.grab_offset
            && pointer.is_finite()
            && count > 0
        {
            let at = (pointer - offset).clamp(0., (count - 1) as f32);
            self.position.animate_to(at, Spring::INTERACTIVE);
        }
    }

    /// Snap to the closest choice at the pointer, even on a release between
    /// frames. Returns a selection only once for a given grab.
    pub fn release(&mut self) -> Option<usize> {
        self.grab_offset?;
        let selection = self.preview();
        self.select(selection);
        Some(selection)
    }

    /// Return to the last committed selection.
    pub fn cancel(&mut self) {
        self.select(self.selection);
    }

    /// Last committed choice. A drag changes only the preview until release.
    pub fn selection(&self) -> usize {
        self.selection
    }

    /// Choice that would be committed by releasing now, even between frames.
    pub fn preview(&self) -> usize {
        if self.grab_offset.is_some() {
            self.position.target.round() as usize
        } else {
            self.selection
        }
    }

    /// Remove all transient motion while preserving the current drag target
    /// and offset. A later cancel can still restore the committed selection.
    pub(crate) fn settle(&mut self) {
        self.position.snap(self.position.target);
        self.pressure.snap(0.);
        self.surface = None;
    }

    /// Smooth position in segment units. It can overshoot briefly.
    pub fn position(&self) -> f32 {
        self.position.value
    }

    /// Signed horizontal speed, in segments per second.
    pub fn velocity(&self) -> f32 {
        self.position.velocity
    }

    /// Amount of lift while held, including the release spring.
    pub fn pressure(&self) -> f32 {
        self.pressure.value.clamp(0., 1.)
    }

    /// Motion intensity for a short slide. Bounded even on long jumps.
    pub fn travel(&self) -> f32 {
        let v = self.velocity().abs();
        v / v.hypot(5.)
    }

    /// Signed deformation in -1..=1. Positive stretches the indicator along
    /// the track, negative compresses it. Both directions of travel stretch
    /// the same way. The surface can rebound after the center has stopped.
    pub fn wobble(&self) -> f32 {
        self.surface
            .as_ref()
            .map_or(0., |drop| (10. * drop.sample().strain.x).clamp(-1., 1.))
    }

    /// Advance the center, lift and surface. Returns true if another frame
    /// is required. As with [substeps], catch-up is limited to 400 ms.
    pub fn step(&mut self, dt: f32) -> bool {
        let held = self.grab_offset.is_some();
        self.pressure.animate_to(
            held as u8 as f32,
            if held {
                Spring::new(0.23, 0.24)
            } else {
                Spring::new(0.30, 0.42)
            },
        );
        if !dt.is_finite() || dt <= 0. {
            return self.surface.is_some() | self.position.step(0.) | self.pressure.step(0.);
        }
        if dt <= 1. / 240. || (self.position.settled() && self.pressure.settled()) {
            return self.advance(dt.min(0.4));
        }
        for h in substeps(dt) {
            if !self.advance(h) {
                return false;
            }
        }
        true
    }

    fn advance(&mut self, dt: f32) -> bool {
        // A release from a stationary grab still has lift velocity. It
        // excites the perpendicular axis without shifting the selection.
        let velocity = |m: &Self| Vec2::new(m.velocity() * THROW, m.pressure.velocity * LIFT);
        let before = velocity(self);
        let moving = self.position.step(dt) | self.pressure.step(dt);
        if !moving && self.surface.is_none() {
            return false;
        }
        let midpoint = (before + velocity(self)) * 0.5;
        let surface = self.surface.get_or_insert_with(|| {
            let mut drop = Droplet::default();
            drop.set_profile(MotionProfile {
                damping: 0.65,
                ..MotionProfile::default()
            });
            drop
        });
        let moving = moving | surface.step(dt, THUMB, midpoint, 0.);
        if !moving {
            self.surface = None;
        }
        moving
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_stretches_then_compresses_and_rebounds_at_different_refresh_rates() {
        for fps in [30, 60, 120, 240] {
            let mut m = SegmentedMotion::new(0);
            m.select(1);
            let mut phases = 0;
            for _ in 0..fps {
                m.step(1. / fps as f32);
                let w = m.wobble();
                assert!((-1.0..=1.0).contains(&w));
                match phases {
                    0 if w > 0.75 => phases += 1,
                    1 if w < -0.05 => phases += 1,
                    2 if w > 0.1 => phases += 1,
                    _ => {}
                }
            }
            assert_eq!(phases, 3);
            assert_eq!(m.wobble(), 0.);
            assert!(!m.step(0.));
        }
    }

    #[test]
    fn drag_recoils_when_stopped_and_release_responds_without_a_position_change() {
        let mut m = SegmentedMotion::new(1);
        m.grab(1.);
        for _ in 0..60 {
            m.step(1. / 60.);
        }
        assert!(!m.step(0.));
        m.drag_to(0., 2);
        m.step(0.07);
        assert!(m.wobble() > 0.8);
        m.step(0.09);
        assert!(m.wobble() < -0.15);
        m.step(0.07);
        assert!(m.wobble() > 0.08);
        for _ in 0..60 {
            m.step(1. / 60.);
        }
        assert_eq!(m.wobble(), 0.);
        assert_eq!(m.release(), Some(0));
        assert!(m.step(0.));
        m.step(0.07);
        assert!(m.wobble() < -0.2);
        m.step(0.09);
        assert!(m.wobble() > 0.05);
        assert_eq!(m.position(), 0.);
    }

    #[test]
    fn drag_preserves_offset_clamps_and_commits_without_waiting_for_a_frame() {
        let mut m = SegmentedMotion::new(1);
        m.grab(1.4);
        m.drag_to(1.8, 3);
        assert_eq!(m.release(), Some(1));
        assert_eq!(m.release(), None);
        m.grab(0.7);
        m.drag_to(100., 3);
        assert_eq!(m.release(), Some(2));
        for _ in 0..120 {
            m.step(1. / 120.);
        }
        assert_eq!(m.position(), 2.);
        assert!(!m.step(0.01));
    }

    #[test]
    fn reverse_and_cancel_leave_no_hidden_motion() {
        let mut m = SegmentedMotion::new(0);
        m.select(4);
        m.step(0.08);
        let before = (m.position(), m.velocity(), m.wobble());
        m.select(1);
        assert_eq!((m.position(), m.velocity(), m.wobble()), before);
        m.grab(2.);
        m.drag_to(-80., 5);
        for _ in 0..60 {
            m.step(1. / 60.);
        }
        assert!(m.pressure() > 0.99);
        assert_eq!(m.position(), 0.);
        m.cancel();
        assert_eq!(m.release(), None);
        for _ in 0..60 {
            m.step(1. / 60.);
        }
        assert_eq!(m.position(), 1.);
        assert_eq!(m.pressure(), 0.);
        assert_eq!(m.wobble(), 0.);
        assert!(!m.step(0.01));
    }
}

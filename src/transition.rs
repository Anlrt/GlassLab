//! Reversible transitions for a surface with moving children.
//!
//! The application supplies elapsed seconds and translation velocity in
//! logical points per second. Simulation is independent of drawing.
//!
//! ```
//! use glass_lab::{MotionGroup, Transition, optics::{Rect, Vec2}};
//!
//! let mut transition = Transition::default();
//! let mut children = MotionGroup::<3>::default();
//! let button = Rect::new(72., 120., 56., 56.);
//! let panel = Rect::new(0., 0., 200., 180.);
//! transition.set(true);
//! let mut redraw = transition.advance(1. / 60.);
//! redraw |= children.advance(1. / 60., &transition, Vec2::ZERO);
//! let surface = transition.morph(button, panel, 28., 24.).glass();
//! let rows = children.sample(&transition, panel.center() - button.center());
//! let p = rows[0].position(&surface, Vec2::ZERO);
//! assert!(redraw && surface.contains(p));
//! ```

use crate::optics::{Animated, Glass, Rect, Shape, Spring, Vec2};
use serde::{Deserialize, Serialize};

fn smooth(x: f32) -> f32 {
    let v = x.clamp(0., 1.);
    v * v * (3. - 2. * v)
}

// A slow spring can inherit a rapid fling on reversal. Compress only the
// excess travel with unit slope at the join and retain the solver's velocity.
fn bounded(value: f32) -> f32 {
    let edge = value.clamp(0., 1.);
    let extra = value - edge;
    edge + extra / (1. + (extra / 0.08).powi(2)).sqrt()
}

/// Tuning for one transition. Durations describe spring response, not a
/// hard stop. Defaults can be overridden individually in a JSON document.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TransitionProfile {
    /// Opening response in seconds, clamped to 0.1..=2.
    pub open_seconds: f32,
    /// Closing response in seconds, clamped to 0.1..=2.
    pub close_seconds: f32,
    /// Rebound of the outline, clamped to 0..=1.
    pub bounce: f32,
    /// Relative difference in response time between first and last child.
    /// Clamped to 0..=0.8. No timers are started on reversal.
    pub stagger: f32,
}

impl Default for TransitionProfile {
    fn default() -> Self {
        Self {
            open_seconds: 0.49,
            close_seconds: 0.43,
            bounce: 0.41,
            stagger: 0.42,
        }
    }
}

impl TransitionProfile {
    fn bounded(self) -> Self {
        let d = Self::default();
        let limit = |v: f32, lo, hi, fallback| {
            if v.is_finite() {
                v.clamp(lo, hi)
            } else {
                fallback
            }
        };
        Self {
            open_seconds: limit(self.open_seconds, 0.1, 2., d.open_seconds),
            close_seconds: limit(self.close_seconds, 0.1, 2., d.close_seconds),
            bounce: limit(self.bounce, 0., 1., d.bounce),
            stagger: limit(self.stagger, 0., 0.8, d.stagger),
        }
    }

    fn ink(self, open: bool, rank: f32) -> Spring {
        // A shared start with graded response means that even an immediate
        // reversal preserves every line's position and velocity.
        let duration = if open {
            self.open_seconds * (1.17 + self.stagger * rank)
        } else {
            self.close_seconds * (0.75 + self.stagger * (0.5 - rank) * 0.55)
        };
        Spring::new(duration, self.bounce * 0.62)
    }
}

/// Geometry sampled from a [Transition]. Corners and directional flow
/// remain continuous when the destination changes mid-flight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Morph {
    pub rect: Rect,
    pub radius: f32,
    pub flow: Vec2,
}

impl Morph {
    pub fn glass(self) -> Glass {
        Glass::new(self.rect)
            .shape(Shape::Rounded(self.radius))
            .flow(self.flow)
    }
}

/// A two-state transition with a leading edge, lateral expansion and ink.
/// Keep one instance per control. [Self::set] never resets velocity.
#[derive(Clone, Copy, Debug)]
pub struct Transition {
    body: Animated,
    span: Animated,
    ink: Animated,
    profile: TransitionProfile,
}

impl Default for Transition {
    fn default() -> Self {
        let rest = Animated::new(0., Spring::SNAPPY);
        Self {
            body: rest,
            span: rest,
            ink: rest,
            profile: TransitionProfile::default(),
        }
    }
}

impl Transition {
    pub fn open(&self) -> bool {
        self.body.target == 1.
    }
    pub fn profile(&self) -> TransitionProfile {
        self.profile
    }
    /// Reconfigure without moving the surface. Non-finite values fall back
    /// to the corresponding default.
    pub fn set_profile(&mut self, profile: TransitionProfile) {
        self.profile = profile.bounded();
        self.set(self.open());
    }
    pub fn set(&mut self, open: bool) {
        let target = if open { 1. } else { 0. };
        let p = self.profile;
        let duration = if open {
            p.open_seconds
        } else {
            p.close_seconds
        };
        self.body
            .animate_to(target, Spring::new(duration, p.bounce));
        self.span.animate_to(
            target,
            Spring::new(duration * if open { 1.32 } else { 0.81 }, p.bounce * 1.13),
        );
        self.ink.animate_to(target, p.ink(open, 0.5));
    }
    /// Returns true while further animation frames are needed.
    pub fn advance(&mut self, dt: f32) -> bool {
        self.body.step(dt) | self.span.step(dt) | self.ink.step(dt)
    }
    /// Finish an interrupted reveal in the requested state immediately.
    pub fn settle(&mut self) {
        self.body.snap(self.body.target);
        self.span.snap(self.span.target);
        self.ink.snap(self.ink.target);
    }
    /// Vertical progress including rebound above 1.
    pub fn progress(&self) -> f32 {
        bounded(self.body.value).max(0.)
    }
    pub fn opacity(&self) -> f32 {
        smooth(self.ink.value)
    }
    pub fn lag(&self) -> f32 {
        bounded(self.body.value) - bounded(self.ink.value)
    }
    pub fn frame(&self, from: Rect, to: Rect) -> Rect {
        let k = bounded(self.body.value);
        let w = bounded(self.span.value);
        if k == w && k == 0. {
            return from;
        }
        if k == w && k == 1. {
            return to;
        }
        let width = from.width + (to.width - from.width) * w;
        let height = from.height + (to.height - from.height) * k;
        let travel = to.center() - from.center();
        // Keep the near edge almost pinned during lift, then let it catch up.
        let center = from.center() + travel * (k + 0.12 * (k - w));
        Rect::centered(
            center,
            Vec2::new(
                width.max(0.7 * from.width.min(to.width)),
                height.max(0.7 * from.height.min(to.height)),
            ),
        )
    }

    /// Interpolate *relative* corner radii so a small circular button
    /// retains round shoulders until there is room for the panel corners.
    pub fn morph(&self, from: Rect, to: Rect, from_radius: f32, to_radius: f32) -> Morph {
        let rect = self.frame(from, to);
        let half = |r: Rect| 0.5 * r.width.min(r.height).max(0.001);
        let a = (from_radius / half(from)).clamp(0., 1.);
        let b = (to_radius / half(to)).clamp(0., 1.);
        let span = bounded(self.span.value);
        let body = bounded(self.body.value);
        let mix = smooth(span * 0.72 + body * 0.28);
        let radius = half(rect) * (a + (b - a) * mix);
        let travel = to.center() - from.center();
        let direction = travel / travel.length().max(1.);
        // Signed shear follows the leading edge and changes direction on
        // recoil. Use only state, never the target, to avoid reversal jumps.
        let shear = ((body - span) * 0.46 + self.body.velocity * 0.0035).clamp(-0.15, 0.15);
        Morph {
            rect,
            radius,
            flow: direction * shear,
        }
    }
}

/// A sampled child pose. The parent supplies layout, colour and hit targets.
/// Offset is in logical points. Both optical effects are zero at rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContentMotion {
    pub offset: Vec2,
    pub scale: f32,
    pub opacity: f32,
    pub bend: f32,
    pub softness: f32,
}

impl ContentMotion {
    /// Map a point relative to the center of the current surface. Use the
    /// result for layout and pointer targeting within the same frame.
    pub fn position(&self, parent: &Glass, local: Vec2) -> Vec2 {
        parent.rect.center() + parent.world_offset(local * self.scale + self.offset)
    }
}

#[derive(Clone, Copy, Debug)]
struct Child {
    reveal: Animated,
    drag: [Animated; 2],
}

/// A fixed set of ink slots attached to an anchored [Transition]. Identify
/// each slot by content so changing order keeps the reveal and drag velocity.
/// For independently appearing and disappearing surfaces use [crate::KeyedMotion].
#[derive(Clone, Debug)]
pub struct KeyedContent<K, const N: usize> {
    keys: Option<[K; N]>,
    motion: MotionGroup<N>,
}

impl<K, const N: usize> Default for KeyedContent<K, N> {
    fn default() -> Self {
        Self {
            keys: None,
            motion: MotionGroup::default(),
        }
    }
}

impl<K: Copy + Eq, const N: usize> KeyedContent<K, N> {
    /// Supply the current visual order. A new key starts from rest and
    /// removed keys release their slots immediately. Advance the parent first.
    pub fn sync(
        &mut self,
        keys: [K; N],
        dt: f32,
        transition: &Transition,
        velocity: Vec2,
        reduced: bool,
    ) -> bool {
        if self.keys.as_ref() != Some(&keys) {
            debug_assert!(
                keys.iter().enumerate().all(|(i, k)| !keys[..i].contains(k)),
                "duplicate content key"
            );
            if let Some(old) = self.keys {
                let prev = self.motion;
                let mut next = MotionGroup::default();
                for (i, key) in keys.iter().enumerate() {
                    if let Some(j) = old.iter().position(|k| k == key) {
                        next.children[i] = prev.children[j];
                    }
                }
                next.settled = None;
                self.motion = next;
            }
            self.keys = Some(keys);
        }
        if reduced {
            for child in &mut self.motion.children {
                child.reveal.snap(transition.body.target);
                for axis in &mut child.drag {
                    axis.snap(0.);
                }
            }
            self.motion.settled = Some(transition.open());
            return false;
        }
        self.motion.advance(dt, transition, velocity)
    }
    /// Poses are returned in the order of the last sync.
    pub fn sample(&self, transition: &Transition, travel: Vec2) -> [ContentMotion; N] {
        self.motion.sample(transition, travel)
    }
}

/// A stack of independently damped children sharing a [Transition].
/// Storage is fixed at creation. No allocation or graphics context is needed.
#[derive(Clone, Copy, Debug)]
pub struct MotionGroup<const N: usize> {
    children: [Child; N],
    settled: Option<bool>,
}

impl<const N: usize> Default for MotionGroup<N> {
    fn default() -> Self {
        let rest = Animated::new(0., Spring::SNAPPY);
        Self {
            children: [Child {
                reveal: rest,
                drag: [rest; 2],
            }; N],
            settled: Some(false),
        }
    }
}

impl<const N: usize> MotionGroup<N> {
    /// Advance alongside [Transition::advance]. Supply the velocity of the
    /// parent anchor, excluding the opening motion. A stationary anchor
    /// uses zero even while the panel itself is expanding.
    pub fn advance(&mut self, dt: f32, transition: &Transition, velocity: Vec2) -> bool {
        let v = if velocity.is_finite() {
            velocity.clamp_length_max(1050.)
        } else {
            Vec2::ZERO
        };
        // A stopped group shares one target. Skip all child springs until
        // the panel moves or the target changes. A constant nonzero velocity
        // can also settle, but its offset must still unwind on release.
        let stationary = v == Vec2::ZERO;
        if stationary && self.settled == Some(transition.open()) {
            return false;
        }
        let mut moving = false;
        for (i, child) in self.children.iter_mut().enumerate() {
            let rank = i as f32 / N.saturating_sub(1).max(1) as f32;
            let response = transition.profile.ink(transition.open(), rank);
            child.reveal.animate_to(transition.body.target, response);
            moving |= child.reveal.step(dt);
            let delay = 0.007 + 0.005 * rank;
            let spring = Spring::new(0.17 + 0.06 * rank, 0.34);
            for (axis, motion) in child.drag.iter_mut().enumerate() {
                motion.animate_to(-v[axis] * delay, spring);
                moving |= motion.step(dt);
            }
        }
        self.settled = (stationary && !moving).then_some(transition.open());
        moving
    }

    /// Sample without advancing time. Travel is the vector from the collapsed
    /// center to the expanded center, in logical points.
    pub fn sample(&self, transition: &Transition, travel: Vec2) -> [ContentMotion; N] {
        let body = bounded(transition.body.value);
        std::array::from_fn(|i| {
            let child = &self.children[i];
            let k = bounded(child.reveal.value);
            let lag = (body - k).clamp(-0.6, 0.6);
            let drag = Vec2::new(child.drag[0].value, child.drag[1].value);
            let lift = (lag * 0.94 + child.reveal.velocity * 0.012).clamp(-0.42, 0.42);
            let activity = (lift.abs() * 2.6 + drag.length() * 0.025).min(1.);
            ContentMotion {
                offset: (drag - travel * (lag * 0.34)).clamp_length_max(22.),
                scale: (1. - 0.25 * lag.abs() - 0.08 * (1. - smooth(k))).clamp(0.78, 1.),
                opacity: smooth((k - 0.07) / 0.82) * smooth(body / 0.64),
                bend: (lift * 0.71 + drag.y * 0.009).clamp(-0.28, 0.28),
                softness: activity,
            }
        })
    }
}

#[cfg(test)]
mod content_tests {
    use super::*;
    #[test]
    fn reorder_reversal_and_settle_preserve_attachment() {
        let mut panel = Transition::default();
        let mut children = KeyedContent::default();
        panel.set(true);
        panel.advance(0.12);
        let v = Vec2::new(95., -250.);
        children.sync(["title", "icon"], 0.12, &panel, v, false);
        let [title, icon] = children.sample(&panel, Vec2::Y * 100.);
        assert_ne!(title, icon);
        panel.set(false);
        children.sync(["icon", "title"], 0., &panel, v, false);
        assert_eq!(children.sample(&panel, Vec2::Y * 100.), [icon, title]);
        panel.settle();
        assert!(!children.sync(["icon", "title"], 0., &panel, v, true));
        for item in children.sample(&panel, Vec2::Y * 100.) {
            assert_eq!(item.offset, Vec2::ZERO);
            assert_eq!(item.opacity, 0.);
            assert_eq!(item.bend, 0.);
        }
    }
}

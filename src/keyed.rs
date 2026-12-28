//! Match logical layout across frames. Keys belong to the application and
//! remain stable when draw order, optical groups or rendering passes change.
use crate::optics::{Animated, Glass, Rect, Shape, Spring, Vec2};
use std::{collections::HashMap, hash::Hash};

/// A target or current layout in logical points. Use the same sample for
/// the surface, its contents and pointer targeting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub rect: Rect,
    pub radius: f32,
    pub opacity: f32,
}

impl Pose {
    pub const fn new(rect: Rect, radius: f32) -> Self {
        Self {
            rect,
            radius,
            opacity: 1.,
        }
    }

    pub fn with_opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity.clamp(0., 1.);
        self
    }

    /// Current outline. Apply opacity to your material and ink as appropriate.
    pub fn glass(self) -> Glass {
        Glass::new(self.rect).shape(Shape::Rounded(self.radius))
    }

    /// Attach ink at a fractional location in the moving rectangle.
    /// (0, 0) is top left and (0.5, 0.5) is the center.
    pub fn position(self, anchor: Vec2) -> Vec2 {
        let r = self.rect;
        Vec2::new(r.x, r.y) + anchor * Vec2::new(r.width, r.height)
    }

    fn geometry(self) -> [f32; 5] {
        let r = self.rect;
        [r.x, r.y, r.width, r.height, self.radius]
    }

    fn bounded(mut self) -> Self {
        self.rect.width = self.rect.width.max(0.);
        self.rect.height = self.rect.height.max(0.);
        self.radius = self
            .radius
            .clamp(0., self.rect.width.min(self.rect.height) * 0.5);
        self.with_opacity(self.opacity)
    }
}

const FADE: Spring = Spring::new(0.24, 0.);

#[derive(Clone, Debug)]
struct Track {
    geometry: [Animated; 5],
    opacity: Animated,
    present: bool,
}

impl Track {
    fn sample(&self) -> Pose {
        let [x, y, w, h, radius] = self.geometry.map(|v| v.value);
        Pose::new(Rect::new(x, y, w, h), radius)
            .with_opacity(self.opacity.value)
            .bounded()
    }

    fn advance(&mut self, dt: f32, reduced: bool) -> bool {
        let mut moving = false;
        for value in self.geometry.iter_mut().chain([&mut self.opacity]) {
            if reduced {
                value.snap(value.target);
            } else {
                moving |= value.step(dt);
            }
        }
        moving
    }
}

/// Keep one map per independently updated layout. Retargeting an existing
/// key preserves position and velocity, even during a fade.
///
/// ```
/// use glass_lab::{KeyedMotion, Pose, optics::{Rect, Vec2}};
/// let mut motion = KeyedMotion::default();
/// let button = Pose::new(Rect::new(12., 20., 44., 44.), 22.);
/// let panel = Pose::new(Rect::new(12., 20., 220., 180.), 16.);
/// motion.sync([("volume", button)], 0., true);
/// let redraw = motion.sync([("volume", panel)], 1. / 60., false);
/// let pose = motion.get("volume").unwrap();
/// let icon = pose.position(Vec2::splat(0.5));
/// assert!(redraw && motion.interactive("volume") && pose.glass().contains(icon));
/// ```
#[derive(Clone, Debug)]
pub struct KeyedMotion<K> {
    tracks: HashMap<K, Track>,
    order: Vec<K>,
    next: Vec<K>,
    spring: Spring,
}

impl<K> Default for KeyedMotion<K> {
    fn default() -> Self {
        Self {
            tracks: HashMap::new(),
            order: Vec::new(),
            next: Vec::new(),
            spring: Spring::SNAPPY,
        }
    }
}

impl<K: Copy + Eq + Hash> KeyedMotion<K> {
    /// Configure movement and resizing. Opacity always uses a damped fade.
    pub fn with_spring(mut self, spring: Spring) -> Self {
        self.spring = spring;
        self
    }

    /// Submit the entire layout once per frame. New keys fade in at their
    /// destinations. Missing keys finish moving while fading out and are
    /// discarded at zero opacity. The first finite pose per key wins.
    ///
    /// Supply seconds in `dt`. Set `reduced` for immediate layout, including
    /// initial placement. Returns true if another frame is needed.
    pub fn sync(
        &mut self,
        targets: impl IntoIterator<Item = (K, Pose)>,
        dt: f32,
        reduced: bool,
    ) -> bool {
        for track in self.tracks.values_mut() {
            track.present = false;
        }
        let mut moving = false;
        self.next.clear();
        for (key, pose) in targets {
            if !pose.geometry().into_iter().all(f32::is_finite) || !pose.opacity.is_finite() {
                continue;
            }
            let pose = pose.bounded();
            let track = self.tracks.entry(key).or_insert_with(|| Track {
                geometry: pose.geometry().map(|x| Animated::new(x, self.spring)),
                opacity: Animated::new(0., FADE),
                present: false,
            });
            if track.present {
                continue;
            }
            track.present = true;
            for (value, target) in track.geometry.iter_mut().zip(pose.geometry()) {
                value.animate_to(target, self.spring);
            }
            track.opacity.animate_to(pose.opacity, FADE);
            moving |= track.advance(dt, reduced);
            self.next.push(key);
        }
        // Keep outgoing layers in their previous relative order. Their
        // remaining geometry motion must not schedule redraws once invisible.
        for &key in &self.order {
            let track = self.tracks.get_mut(&key).unwrap();
            if !track.present {
                track.opacity.animate_to(0., FADE);
                let active = track.advance(dt, reduced);
                if track.opacity.value == 0. && track.opacity.velocity == 0. {
                    self.tracks.remove(&key);
                } else {
                    self.next.push(key);
                    moving |= active;
                }
            }
        }
        std::mem::swap(&mut self.order, &mut self.next);
        moving
    }

    /// Sample a key, including a fading exit until it becomes invisible.
    pub fn get(&self, key: K) -> Option<Pose> {
        self.tracks.get(&key).map(Track::sample)
    }

    /// Paint in layout order, followed by outgoing keys in their prior order.
    pub fn iter(&self) -> impl Iterator<Item = (K, Pose)> + '_ {
        self.order
            .iter()
            .map(|&key| (key, self.tracks[&key].sample()))
    }

    /// Only visible, nonempty targets can receive input. Exits lose it
    /// immediately, even during the first frame of a fade.
    pub fn interactive(&self, key: K) -> bool {
        self.tracks.get(&key).is_some_and(|track| {
            let pose = track.sample();
            track.present
                && track.opacity.target > 0.
                && pose.opacity > 0.
                && pose.rect.width > 0.
                && pose.rect.height > 0.
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUTTON: Pose = Pose::new(Rect::new(44., 80., 48., 48.), 24.);
    const PANEL: Pose = Pose::new(Rect::new(200., 40., 320., 120.), 14.);

    #[test]
    fn reorder_insertion_and_exit_use_identity_and_release_invisible_tracks() {
        let mut m = KeyedMotion::default();
        let start = [(1, BUTTON), (2, PANEL), (3, BUTTON)];
        assert!(!m.sync(start, 0., true));
        let next = [(3, PANEL), (4, BUTTON), (3, BUTTON)];
        assert!(m.sync(next, 0., false));
        assert_eq!(m.iter().map(|(k, _)| k).collect::<Vec<_>>(), [3, 4, 1, 2]);
        assert_eq!(m.get(3), Some(BUTTON));
        assert_eq!(m.get(4), Some(BUTTON.with_opacity(0.)));
        assert!(!m.interactive(1) && !m.interactive(2) && !m.interactive(4));
        m.sync(next, 0.05, false);
        assert!(m.interactive(3) && m.interactive(4));
        assert!(m.get(3).unwrap().rect.width > BUTTON.rect.width);
        assert!((m.get(1).unwrap().opacity + m.get(4).unwrap().opacity - 1.).abs() < 1e-5);
        assert!(!m.sync(next, 30., false));
        assert_eq!(m.iter().collect::<Vec<_>>(), &next[..2]);
        assert_eq!(m.tracks.len(), 2);
        assert!(!m.sync(next, 1. / 60., false));
    }

    #[test]
    fn resize_reversal_and_reappearance_retain_every_velocity() {
        let mut m = KeyedMotion::default();
        let sample = |m: &KeyedMotion<u8>| {
            let t = &m.tracks[&1];
            (
                t.sample(),
                t.geometry.map(|x| x.velocity),
                t.opacity.velocity,
            )
        };
        m.sync([(1, BUTTON)], 0., true);
        m.sync([(1, PANEL)], 0.04, false);
        let before = sample(&m);
        assert!(before.1.iter().all(|v| *v != 0.));
        let resized = [(1, Pose::new(Rect::new(0., 0., 32., 40.), 9.))];
        m.sync(resized, 0., false);
        assert_eq!(before, sample(&m));
        m.sync([], 0., false);
        assert_eq!(before, sample(&m));
        m.sync([], 0.01, false);
        let fading = sample(&m);
        assert!(fading.2 < 0.);
        m.sync([(1, BUTTON)], 0., false);
        assert_eq!(fading, sample(&m));
        assert!(m.interactive(1));
        assert!(!m.sync(resized, 0., true));
        assert_eq!(sample(&m), (resized[0].1, [0.; 5], 0.));
        assert!(!m.sync([], 0., true));
        assert!(m.get(1).is_none());
    }

    #[test]
    fn repeated_toggles_agree_at_60_and_120_hz_and_settle() {
        let mut a = KeyedMotion::default().with_spring(Spring::new(0.47, 0.22));
        a.sync([(0, BUTTON)], 0., true);
        let mut b = a.clone();
        let mut rebound = false;
        for frame in 0..240 {
            let open = frame >= 60 || frame / 5 % 2 == 0;
            let layout = [(0, if open { PANEL } else { BUTTON }), (1, PANEL)];
            let targets = layout.iter().take(if open { 2 } else { 1 }).copied();
            let more = a.sync(targets.clone(), 1. / 60., false);
            b.sync(targets.clone(), 1. / 120., false);
            assert_eq!(more, b.sync(targets, 1. / 120., false));
            let pose = a.get(0).unwrap();
            rebound |= pose.rect.width > PANEL.rect.width;
            assert_eq!(pose.position(Vec2::splat(0.5)), pose.glass().rect.center());
            for (key, p) in a.iter() {
                let q = b.get(key).unwrap();
                for (x, y) in p.geometry().into_iter().zip(q.geometry()) {
                    assert!((x - y).abs() < 0.001);
                }
                assert!((p.opacity - q.opacity).abs() < 0.0001);
            }
        }
        assert!(rebound);
        assert_eq!(a.get(0), Some(PANEL));
        assert!(!a.sync([(0, PANEL), (1, PANEL)], 0., false));
        assert!(!a.sync([], 10., false));
        assert!(a.tracks.is_empty());
    }
}

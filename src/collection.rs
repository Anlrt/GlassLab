//! Virtualized, fixed-extent collections. Keep one [Collection] per viewport.
//! Only the keys and an index scale with the data set. Use [Collection::visible]
//! to declare or paint cells and clip their output to [Collection::viewport].
//!
//! ```
//! use glass_lab::{collection::{Collection, Layout}, optics::Rect, routing::Direction};
//! let mut list = Collection::default();
//! list.set_layout(Rect::new(0., 0., 600., 300.), Layout::grid(3, 92., 12.));
//! list.set_items(0..1000);
//! list.navigate(Direction::Down);
//! assert_eq!(list.focused(), Some(3));
//! assert!(list.visible().count() <= 12);
//! ```
mod cells;
pub use cells::Cells;

use crate::{
    layout::{DuplicateKey, checked_index},
    optics::{Animated, Rect, Spring, Vec2},
    routing::Direction,
};
use std::collections::{HashMap, hash_map::Entry};
use std::hash::Hash;
use std::ops::Range;

const SCROLL: Spring = Spring::new(0.23, 0.);
const DRAG_SLOP: f32 = 5.;

/// All dimensions are logical points. One band is a carousel item or a grid row.
/// The viewport determines the size across the direction of scrolling.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Layout {
    horizontal: bool,
    columns: usize,
    extent: f32,
    gap: f32,
}

impl Layout {
    /// One horizontal strip. Items occupy the height of the viewport.
    pub fn carousel(width: f32, gap: f32) -> Self {
        Self {
            horizontal: true,
            ..Self::list(width, gap)
        }
    }

    /// One vertical strip. Items occupy the width of the viewport.
    pub fn list(row_height: f32, gap: f32) -> Self {
        Self::grid(1, row_height, gap)
    }

    /// Equal-width columns in row-major order. Pass a new column count on resize.
    pub fn grid(columns: usize, row_height: f32, gap: f32) -> Self {
        Self {
            horizontal: false,
            columns: columns.max(1),
            extent: if row_height.is_finite() && row_height > 0. {
                row_height
            } else {
                1.
            },
            gap: if gap.is_finite() { gap.max(0.) } else { 0. },
        }
    }

    fn stride(self) -> f32 {
        self.extent + self.gap
    }

    fn along(self, v: Vec2) -> f32 {
        if self.horizontal { v.x } else { v.y }
    }
}

struct Press<K> {
    key: Option<K>,
    start: Vec2,
    last: Vec2,
    dragging: bool,
}

/// A scroll position and selection attached to stable model keys, never
/// to recycled slots. Input and returned bounds use the viewport's space.
pub struct Collection<K> {
    keys: Vec<K>,
    indices: HashMap<K, usize>,
    layout: Layout,
    viewport: Rect,
    offset: Animated,
    reduced: bool,
    focus: Option<K>,
    preferred: Option<K>,
    press: Option<Press<K>>,
}

impl<K> Default for Collection<K> {
    fn default() -> Self {
        Self {
            keys: Vec::new(),
            indices: HashMap::new(),
            layout: Layout::list(1., 0.),
            viewport: Rect::new(0., 0., 0., 0.),
            offset: Animated::new(0., SCROLL),
            reduced: false,
            focus: None,
            preferred: None,
            press: None,
        }
    }
}

fn inside(rect: Rect, p: Vec2) -> bool {
    p.x >= rect.x && p.y >= rect.y && p.x < rect.x + rect.width && p.y < rect.y + rect.height
}

impl<K: Copy + Eq + Hash> Collection<K> {
    /// Validate model IDs before replacing the data. A duplicate reports both
    /// input indices and leaves selection, scroll and pending gestures intact.
    pub fn try_set_items(
        &mut self,
        keys: impl IntoIterator<Item = K>,
    ) -> Result<(), DuplicateKey<K>> {
        let keys: Vec<_> = keys.into_iter().collect();
        let indices = checked_index(keys.iter().copied(), |i| vec![i])?;
        let old_index = self.focus_index();
        self.keys = keys;
        self.indices = indices;
        self.reconcile_items(old_index);
        Ok(())
    }

    /// Rebuild the index on data changes, not on animation frames. The first
    /// occurrence of a duplicate wins. For diagnostics use [Self::try_set_items].
    /// A filtered selection temporarily falls
    /// back to the nearest surviving index until the original key returns or
    /// the user makes a new selection.
    pub fn set_items(&mut self, keys: impl IntoIterator<Item = K>) {
        let old_index = self.focus_index();
        self.keys.clear();
        self.indices.clear();
        for key in keys {
            if let Entry::Vacant(slot) = self.indices.entry(key) {
                slot.insert(self.keys.len());
                self.keys.push(key);
            }
        }
        self.reconcile_items(old_index);
    }

    fn focus_index(&self) -> usize {
        self.focus
            .and_then(|k| self.indices.get(&k))
            .copied()
            .unwrap_or(0)
    }

    fn reconcile_items(&mut self, old_index: usize) {
        let keep = |key: &K| self.indices.contains_key(key);
        self.focus = self
            .preferred
            .filter(keep)
            .or_else(|| self.focus.filter(keep))
            .or_else(|| {
                self.keys
                    .get(old_index.min(self.len().saturating_sub(1)))
                    .copied()
            });
        self.preferred = self.preferred.or(self.focus);
        if self.is_empty() || self.pressed().is_some_and(|k| !keep(&k)) {
            self.cancel();
        }
        self.reframe();
    }

    /// A zero or invalid viewport suspends drawing and cancels capture.
    /// Calling this with unchanged geometry has no effect on a pending scroll.
    pub fn set_layout(&mut self, viewport: Rect, layout: Layout) {
        let valid = viewport.width > 0.
            && viewport.height > 0.
            && viewport.center().is_finite()
            && (viewport.x + viewport.width).is_finite()
            && (viewport.y + viewport.height).is_finite();
        let viewport = if valid {
            viewport
        } else {
            Rect::new(0., 0., 0., 0.)
        };
        if self.viewport == viewport && self.layout == layout {
            return;
        }
        if !valid || self.layout.horizontal != layout.horizontal {
            self.cancel();
        }
        self.viewport = viewport;
        self.layout = layout;
        self.reframe();
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
    pub fn viewport(&self) -> Rect {
        self.viewport
    }
    pub fn focused(&self) -> Option<K> {
        self.focus
    }
    pub fn offset(&self) -> f32 {
        self.offset.value
    }

    fn span(&self) -> f32 {
        self.layout
            .along(Vec2::new(self.viewport.width, self.viewport.height))
    }

    pub fn max_offset(&self) -> f32 {
        if self.is_empty() || self.span() == 0. {
            return 0.;
        }
        let last = (self.len() - 1) / self.layout.columns;
        (last as f32 * self.layout.stride() + self.layout.extent - self.span()).max(0.)
    }

    fn reframe(&mut self) {
        let mut offset = self.offset().min(self.max_offset());
        if self.press.is_none()
            && let Some(key) = self.focus
        {
            offset = self.reveal(self.indices[&key], offset);
        }
        self.offset.snap(offset);
    }

    // Shift only as far as necessary, aligning oversized cells to the start.
    fn reveal(&self, index: usize, offset: f32) -> f32 {
        let start = (index / self.layout.columns) as f32 * self.layout.stride();
        let slack = (self.span() - self.layout.extent).max(0.);
        offset.clamp(start - slack, start).min(self.max_offset())
    }

    fn scroll_to(&mut self, target: f32) {
        let target = target.clamp(0., self.max_offset());
        if self.reduced {
            self.offset.snap(target);
        } else {
            self.offset.animate_to(target, SCROLL);
        }
    }

    /// Bring the current focus back after a wheel scroll or modal dismissal.
    /// Keep the preferred key of a temporarily filtered selection.
    pub fn reveal_focused(&mut self) {
        if let Some(key) = self.focus {
            self.scroll_to(self.reveal(self.indices[&key], self.offset()));
        }
    }

    /// Select and reveal a key. Returns false if the key is absent.
    pub fn focus(&mut self, key: K) -> bool {
        let Some(&index) = self.indices.get(&key) else {
            return false;
        };
        self.cancel();
        self.focus = Some(key);
        self.preferred = Some(key);
        // Reverse from what is visible now. The old destination may still
        // be several columns away when a directional repeat is interrupted.
        self.scroll_to(self.reveal(index, self.offset()));
        true
    }

    /// Arrow navigation stops at row edges. Next and Previous follow linear
    /// order. Down into a short last row selects its nearest available column.
    /// Returns false at a boundary so the host can move to another region.
    pub fn navigate(&mut self, direction: Direction) -> bool {
        use Direction::*;
        let Some(key) = self.focus else {
            return false;
        };
        let idx = self.indices[&key];
        let cols = self.layout.columns;
        let horizontal = self.layout.horizontal;
        let next = match direction {
            Previous => idx.checked_sub(1),
            Next => Some(idx + 1),
            Left if horizontal || !idx.is_multiple_of(cols) => idx.checked_sub(1),
            Right if horizontal || !(idx + 1).is_multiple_of(cols) => Some(idx + 1),
            Up if !horizontal => idx.checked_sub(cols),
            Down if !horizontal && idx / cols < (self.len() - 1) / cols => {
                Some((idx + cols).min(self.len() - 1))
            }
            _ => None,
        };
        let Some(&key) = next.and_then(|i| self.keys.get(i)) else {
            // A wheel may have moved the focused item off screen. An
            // outward arrow should reveal it even at the end of the list.
            if self.press.is_none() {
                self.scroll_to(self.reveal(idx, self.offset()));
            }
            return false;
        };
        self.focus(key)
    }

    /// Wheel delta in points, positive towards later items. Pointer scrolling
    /// can move the selection out of view. Arrow navigation reveals it again.
    pub fn scroll_by(&mut self, delta: f32) {
        if delta.is_finite() && delta != 0. {
            if let Some(press) = self.press.as_mut() {
                press.dragging = true;
            }
            self.scroll_to(self.offset.target + delta);
        }
    }

    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced = reduced;
        if reduced {
            self.offset.snap(self.offset.target);
        }
    }

    /// Advance the spring in seconds. True requests another animation frame.
    pub fn step(&mut self, dt: f32) -> bool {
        let moving = self.offset.step(dt);
        if moving {
            let clamped = self.offset.value.clamp(0., self.max_offset());
            if clamped != self.offset.value {
                let target = self.offset.target;
                self.offset.snap(clamped);
                self.scroll_to(target);
            }
        }
        moving
    }

    fn column(&self) -> (f32, f32) {
        let n = self.layout.columns as f32;
        // Narrow grids shrink the cross-axis gap before collapsing the cells.
        let gap = self.layout.gap.min((self.viewport.width / n - 1.).max(0.));
        let width = (self.viewport.width - gap * (n - 1.)) / n;
        (width, width + gap)
    }

    fn rect(&self, index: usize) -> Rect {
        let l = self.layout;
        let start = (index / l.columns) as f32 * l.stride() - self.offset();
        let v = self.viewport;
        if l.horizontal {
            Rect::new(v.x + start, v.y, l.extent, v.height)
        } else {
            let (width, stride) = self.column();
            Rect::new(
                v.x + (index % l.columns) as f32 * stride,
                v.y + start,
                width,
                l.extent,
            )
        }
    }

    /// Unclipped bounds at the current animated position, even offscreen.
    pub fn bounds(&self, key: K) -> Option<Rect> {
        self.indices.get(&key).map(|&i| self.rect(i))
    }

    fn range(&self) -> Range<usize> {
        if self.span() == 0. {
            return 0..0;
        }
        let stride = self.layout.stride();
        let first = (self.offset() / stride).floor() as usize;
        let end = ((self.offset() + self.span()) / stride).ceil() as usize;
        let index = |band: usize| band.saturating_mul(self.layout.columns).min(self.len());
        index(first.saturating_sub(1))..index(end.saturating_add(1))
    }

    /// Iterate only the viewport bands plus one overscan band at either end.
    /// Clip their painting to the viewport. No items are allocated here.
    pub fn visible(&self) -> impl ExactSizeIterator<Item = (K, Rect)> + DoubleEndedIterator + '_ {
        self.range().map(|i| (self.keys[i], self.rect(i)))
    }

    /// Constant-time hit testing. Gaps and overscan cells are not selectable.
    pub fn hit(&self, point: Vec2) -> Option<K> {
        if !inside(self.viewport, point) {
            return None;
        }
        let local = point - Vec2::new(self.viewport.x, self.viewport.y);
        let band = ((self.layout.along(local) + self.offset()) / self.layout.stride()) as usize;
        let col = if self.layout.horizontal {
            0
        } else {
            (local.x / self.column().1) as usize
        };
        let i = band.checked_mul(self.layout.columns)?.checked_add(col)?;
        self.keys
            .get(i)
            .copied()
            .filter(|_| inside(self.rect(i), point))
    }

    /// Start a pointer gesture. Empty space inside the viewport can also pan.
    pub fn press(&mut self, point: Vec2) {
        self.cancel();
        if inside(self.viewport, point) && !self.is_empty() {
            self.offset.snap(self.offset.value);
            self.press = Some(Press {
                key: self.hit(point),
                start: point,
                last: point,
                dragging: false,
            });
        }
    }

    /// Stable owner of the press, including when dragged offscreen.
    pub fn pressed(&self) -> Option<K> {
        self.press.as_ref().and_then(|p| p.key)
    }
    pub fn is_dragging(&self) -> bool {
        self.press.as_ref().is_some_and(|p| p.dragging)
    }

    pub fn drag(&mut self, point: Vec2) {
        if !point.is_finite() {
            self.cancel();
            return;
        }
        let Some(press) = self.press.as_mut() else {
            return;
        };
        press.dragging |= point.distance_squared(press.start) >= DRAG_SLOP * DRAG_SLOP;
        if press.dragging {
            let delta = self.layout.along(press.last - point);
            press.last = point;
            self.offset
                .snap((self.offset() + delta).clamp(0., self.max_offset()));
        }
    }

    /// A click requires the same stable key on press and release, with less
    /// than five points of movement and no intervening wheel gesture.
    pub fn release(&mut self, point: Vec2) -> Option<K> {
        self.drag(point);
        let press = self.press.take()?;
        let key = press.key?;
        if press.dragging || self.hit(point) != Some(key) {
            return None;
        }
        self.focus(key);
        Some(key)
    }

    pub fn cancel(&mut self) {
        self.press = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Direction::*;

    const AREA: Rect = Rect::new(12., 20., 320., 210.);

    fn grid(n: usize) -> Collection<usize> {
        let mut c = Collection::default();
        c.set_layout(AREA, Layout::grid(3, 100., 10.));
        c.set_items(0..n);
        c
    }

    #[test]
    fn layout_and_hit_testing_share_a_clip_and_exclude_gaps() {
        let c = grid(1000);
        assert_eq!(c.visible().len(), 9);
        assert_eq!(c.bounds(4), Some(Rect::new(122., 130., 100., 100.)));
        assert_eq!(c.hit(Vec2::new(122., 130.)), Some(4));
        for p in [
            (11., 20.),
            (112., 25.),
            (122., 129.),
            (332., 210.),
            (17., 230.),
            (17., 250.),
        ] {
            assert_eq!(c.hit(p.into()), None);
        }
        assert_eq!(c.bounds(1000), None);
    }

    #[test]
    fn visible_work_is_bounded_even_during_long_jumps() {
        for n in [10, 100, 1000] {
            let mut c = grid(n);
            assert!(c.focus(n - 1));
            for _ in 0..120 {
                assert!(c.visible().len() <= 15);
                assert!(c.visible().all(|(k, r)| c.bounds(k) == Some(r)));
                if !c.step(1. / 120.) {
                    break;
                }
            }
            assert_eq!(c.offset(), c.max_offset());
            assert_eq!(c.bounds(n - 1).unwrap().y, 130.);
            assert!(!c.step(1. / 60.));
        }
    }

    #[test]
    fn navigation_handles_incomplete_rows_and_stops_at_boundaries() {
        let mut c = grid(8);
        assert!(!c.navigate(Left));
        assert!(c.focus(5));
        assert!(!c.navigate(Right));
        assert!(c.navigate(Down));
        assert_eq!(c.focused(), Some(7));
        assert!(!c.navigate(Down));
        assert!(c.navigate(Previous));
        assert!(!c.navigate(Left));
        assert!(c.navigate(Up));
        assert_eq!(c.focused(), Some(3));
        assert!(c.navigate(Next));
        assert_eq!(c.focused(), Some(4));
    }

    #[test]
    fn focus_returns_after_filtering_unless_the_user_navigates() {
        let mut c = grid(40);
        c.focus(29);
        c.set_items(0..8);
        assert_eq!(c.focused(), Some(7));
        c.set_items([]);
        assert!(c.is_empty());
        assert_eq!(c.focused(), None);
        assert!(!c.navigate(Next));
        assert_eq!(c.offset(), 0.);
        c.set_items((0..40).rev());
        assert_eq!(c.focused(), Some(29));
        c.set_items([2, 4, 4, 8]);
        assert_eq!(c.len(), 3);
        assert!(c.navigate(Previous));
        c.set_items(0..40);
        assert_eq!(c.focused(), Some(4));
    }

    #[test]
    fn a_captured_key_survives_virtualization_and_cannot_click_a_replacement() {
        let mut c = grid(80);
        let point = c.bounds(2).unwrap().center();
        c.press(point);
        c.drag(point - Vec2::new(0., 700.));
        assert!(c.is_dragging());
        assert_eq!(c.pressed(), Some(2));
        assert!(!c.visible().any(|(key, _)| key == 2));
        c.set_items((0..80).rev());
        assert_eq!(c.pressed(), Some(2));
        assert_eq!(c.release(point), None);
        assert_eq!(c.pressed(), None);
        c.press(point);
        c.set_items(0..80);
        assert_eq!(c.release(point), None);
        c.press(point);
        let owner = c.pressed().unwrap();
        c.set_items((0..80).filter(|k| *k != owner));
        assert_eq!(c.pressed(), None);
        assert_eq!(c.release(point), None);
        c.press(point);
        assert_eq!(c.release(point), Some(3));
        assert_eq!(c.focused(), Some(3));
    }

    #[test]
    fn outward_arrow_recovers_focus_after_wheel_scroll() {
        let mut c = grid(120);
        c.set_reduced_motion(true);
        c.scroll_by(500.);
        assert!(c.offset() > 0.);
        assert!(!c.navigate(Up));
        assert_eq!(c.offset(), 0.);
    }

    #[test]
    fn carousel_retargets_and_resizing_respects_reduced_motion() {
        let mut c = grid(40);
        let layout = Layout::carousel(100., 10.);
        c.set_layout(AREA, layout);
        assert!(c.focus(7));
        assert!(c.step(0.01));
        let current = c.offset();
        assert!(current > 0. && current < 550.);
        c.set_layout(AREA, layout);
        c.navigate(Left);
        assert_eq!(c.offset(), current);
        c.set_reduced_motion(true);
        assert_eq!(c.offset(), 440.);
        assert!(!c.step(0.01));
        assert_eq!(c.hit(Vec2::new(331., 20.)), Some(6));
        c.set_layout(Rect::new(12., 20., 210., 120.), layout);
        assert_eq!(c.offset(), 550.);
        c.scroll_by(99999.);
        assert_eq!(c.offset(), c.max_offset());
        assert!(c.navigate(Right));
        assert_eq!(c.offset(), 770.);
        c.scroll_by(-99999.);
        assert_eq!(c.offset(), 0.);
    }

    #[test]
    fn invalid_inputs_cannot_poison_subsequent_scrolls() {
        let mut c = grid(10);
        c.set_layout(AREA, Layout::list(f32::NAN, f32::INFINITY));
        c.scroll_by(f32::INFINITY);
        assert!(c.offset().is_finite());
        c.press(Vec2::new(13., 21.));
        c.drag(Vec2::NAN);
        assert_eq!(c.pressed(), None);
        c.set_layout(Rect::new(0., 0., f32::NAN, 0.), Layout::list(60., 10.));
        assert_eq!(c.visible().len(), 0);
        assert!(!c.step(f32::NAN));
        c.set_layout(AREA, Layout::list(60., 10.));
        c.set_reduced_motion(true);
        c.focus(9);
        assert_eq!(c.offset(), 480.);
    }
}

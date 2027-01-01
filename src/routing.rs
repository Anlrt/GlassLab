//! Optional single-pointer routing and keyboard/controller focus. No window,
//! clock or drawing feature is required. Publish the current layout with
//! [Router::update] and deliver **all** returned pairs in order to the keyed
//! controls, including cancellations before discarding a removed control.
//! Bounds and delivered pointer events share a local coordinate system.
//! Use [ModalStack] above per-layer routers to keep input and focus in the
//! topmost dialog, including during interrupted opening and closing motion.
//!
//! ```
//! use glass_lab::{controls::{Event, GlassButton}, optics::{Rect, Shape, Vec2},
//!     routing::{Router, Space, Target}};
//! let mut button = GlassButton::new("More");
//! let mut router = Router::default();
//! let bounds = Rect::new(0., 0., 96., 36.);
//! let panel = Space::default().translated(Vec2::new(10., 20.));
//! let target = Target::new("more", bounds).space(panel).shape(Shape::Capsule);
//! assert!(router.update([target]).is_empty());
//! let p = Vec2::new(50., 40.);
//! let mut clicks = 0;
//! for input in [Event::Press(p), Event::Release(p)] {
//!     for (key, event) in router.route(input) {
//!         assert_eq!(key, "more");
//!         clicks += usize::from(button.interact(bounds, event).is_some());
//!     }
//! }
//! assert_eq!(clicks, 1);
//! ```

use crate::{
    controls::Event,
    optics::{Glass, Rect, Shape, Vec2},
};

mod modal;
pub use modal::{CloseToken, FocusRestore, InputLayer, ModalStack};

fn valid(r: Rect) -> bool {
    r.width > 0. && r.height > 0. && r.center().is_finite()
}

fn intersection(a: Rect, b: Rect) -> Rect {
    if !valid(a) || !valid(b) {
        return Rect::new(0., 0., 0., 0.);
    }
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    Rect::new(
        x,
        y,
        (a.x + a.width).min(b.x + b.width) - x,
        (a.y + a.height).min(b.y + b.height) - y,
    )
}

/// A copyable parent transform. Use the same units for root-space pointer
/// events and layout. For pixel events, start with `Space::default().scaled(dpi)`.
#[derive(Clone, Copy, Debug)]
pub struct Space {
    origin: Vec2,
    scale: f32,
    clip: Option<Rect>,
}

impl Default for Space {
    fn default() -> Self {
        Self {
            origin: Vec2::ZERO,
            scale: 1.,
            clip: None,
        }
    }
}

impl Space {
    /// Offset in the current space. Use a negative scroll offset after clipping.
    pub fn translated(mut self, offset: Vec2) -> Self {
        self.origin += offset * self.scale;
        self
    }

    /// Uniform child scale. Invalid or non-positive scales hide the subtree.
    pub fn scaled(mut self, factor: f32) -> Self {
        self.scale *= factor.max(0.);
        self
    }

    /// Intersect a local viewport with the inherited clip. Later child
    /// translations leave this viewport in place.
    pub fn clipped(mut self, viewport: Rect) -> Self {
        let clip = self.world(viewport);
        self.clip = Some(self.clip.map_or(clip, |outer| intersection(outer, clip)));
        self
    }

    fn world(self, r: Rect) -> Rect {
        Rect::new(
            self.origin.x + r.x * self.scale,
            self.origin.y + r.y * self.scale,
            r.width * self.scale,
            r.height * self.scale,
        )
    }

    fn local(self, p: Vec2) -> Vec2 {
        (p - self.origin) / self.scale
    }
}

/// The host maps device-specific buttons and implements repeat timing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Keyboard,
    Controller,
}

/// Focus movement only. Use [Event::Step] to change a slider value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Next,
    Previous,
    Left,
    Right,
    Up,
    Down,
}

/// One unique, stable key per control. Use its resting allocation even when
/// animating press feedback. The default hit shape is a rectangle.
#[derive(Clone, Copy, Debug)]
pub struct Target<K> {
    key: K,
    bounds: Rect,
    shape: Option<Shape>,
    lens: Option<Glass>,
    space: Space,
    z: i32,
    enabled: bool,
    click: bool,
    scope: Option<K>,
    neighbors: [Option<K>; 6],
}

impl<K: Copy> Target<K> {
    pub fn new(key: K, bounds: Rect) -> Self {
        Self {
            key,
            bounds,
            shape: None,
            lens: None,
            space: Space::default(),
            z: 0,
            enabled: true,
            click: false,
            scope: None,
            neighbors: [None; 6],
        }
    }

    pub fn space(mut self, space: Space) -> Self {
        self.space = space;
        self
    }

    pub fn shape(mut self, shape: Shape) -> Self {
        self.shape = Some(shape);
        self
    }

    /// Also accept an overhanging slider thumb or segmented lens. Navigation
    /// still uses the stable allocation. Supply the lens in local coordinates.
    pub fn lens(mut self, lens: Glass) -> Self {
        self.lens = Some(lens);
        self
    }

    /// Greater z wins. Ties follow paint order, last on top.
    pub fn z(mut self, z: i32) -> Self {
        self.z = z;
        self
    }

    /// Disable hidden or exiting controls immediately, even while still drawn.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Require a release on this same topmost target. Buttons and menu
    /// rows can opt in to prevent clicks through a clip or new overlay.
    /// Draggable controls should retain the default unrestricted release.
    pub fn click(mut self) -> Self {
        self.click = true;
        self
    }

    /// Group controls by the key to restore when the group disappears.
    /// Enter with [Router::focus] or an explicit [Self::neighbor].
    pub fn scope(mut self, anchor: K) -> Self {
        self.scope = Some(anchor);
        self
    }

    /// Override a single focus edge, including entry to or exit from a scope.
    /// Missing or unavailable destinations fall back to ordinary navigation.
    pub fn neighbor(mut self, direction: Direction, key: K) -> Self {
        self.neighbors[direction as usize] = Some(key);
        self
    }

    fn visible(&self) -> Rect {
        let r = self.space.world(self.bounds);
        self.space.clip.map_or(r, |clip| intersection(r, clip))
    }

    fn contains(&self, p: Vec2) -> bool {
        p.is_finite()
            && self.space.clip.is_none_or(|r| inside(r, p))
            && self.contains_local(self.space.local(p))
    }

    fn contains_local(&self, p: Vec2) -> bool {
        (inside(self.bounds, p)
            && self
                .shape
                .is_none_or(|shape| Glass::new(self.bounds).shape(shape).contains(p)))
            || self.lens.is_some_and(|lens| lens.contains(p))
    }
}

fn inside(r: Rect, p: Vec2) -> bool {
    p.x >= r.x && p.x < r.x + r.width && p.y >= r.y && p.y < r.y + r.height
}

/// Persistent interaction state. The host owns the controls and their values.
/// Each operation returns a short ordered list of local [Event]s for dispatch.
#[derive(Debug)]
pub struct Router<K> {
    targets: Vec<Target<K>>,
    capture: Option<K>,
    pointer: Option<Vec2>,
    hover: Option<(K, Vec2)>,
    focus: Option<K>,
    source: Option<Source>,
}

impl<K> Default for Router<K> {
    fn default() -> Self {
        Self {
            targets: Vec::new(),
            capture: None,
            pointer: None,
            hover: None,
            focus: None,
            source: None,
        }
    }
}

impl<K: Copy + Eq> Router<K> {
    pub fn focused(&self) -> Option<K> {
        self.focus
    }

    pub fn source(&self) -> Option<Source> {
        self.source
    }

    pub fn captured(&self) -> Option<K> {
        self.capture
    }

    pub fn hovered(&self) -> Option<K> {
        self.hover.map(|(key, _)| key)
    }

    // A replacement can keep the same key and bounds while changing what
    // lies under a stationary pointer. Re-evaluate it on the next update.
    pub(crate) fn invalidate_hover(&mut self, key: K) -> bool {
        if self.capture.is_none() && self.hovered() == Some(key) {
            self.hover = None;
            return true;
        }
        false
    }

    fn target(&self, key: K) -> Option<&Target<K>> {
        self.targets.iter().find(|t| t.key == key)
    }

    /// Topmost available target, independent of capture.
    pub fn hit(&self, p: Vec2) -> Option<K> {
        self.targets
            .iter()
            .filter(|t| t.contains(p))
            .max_by_key(|t| t.z)
            .map(|t| t.key)
    }

    /// Replace the layout in sequential navigation order. Storage is reused.
    /// A missing, fully clipped or disabled owner loses capture immediately.
    /// If focus vanishes, prefer its old position within the same scope,
    /// then that scope's anchor, then the first available root control.
    pub fn update(&mut self, targets: impl IntoIterator<Item = Target<K>>) -> Vec<(K, Event)> {
        let hovered = self
            .hovered()
            .and_then(|k| self.target(k))
            .map(|t| (t.key, t.bounds));
        let old = self.focus.and_then(|key| {
            self.targets
                .iter()
                .enumerate()
                .find(|(_, t)| t.key == key)
                .map(|(i, t)| (i, t.scope))
        });
        self.targets.clear();
        self.targets.extend(
            targets
                .into_iter()
                .filter(|t| t.enabled && valid(t.visible())),
        );
        debug_assert!(
            self.targets
                .iter()
                .enumerate()
                .all(|(i, target)| !self.targets[..i].iter().any(|t| t.key == target.key)),
            "duplicate routing key"
        );
        let mut out = Vec::new();
        if let Some(key) = self.capture
            && self.target(key).is_none()
        {
            self.capture = None;
            self.hover = None;
            out.push((key, Event::Cancel));
        }
        if let Some((i, scope)) = old
            && self.focus.is_some_and(|key| self.target(key).is_none())
        {
            let at = i.min(self.targets.len());
            let next = self.targets[at..]
                .iter()
                .chain(self.targets[..at].iter().rev())
                .find(|t| t.scope == scope)
                .or_else(|| scope.and_then(|key| self.target(key)))
                .or_else(|| self.targets.iter().find(|t| t.scope.is_none()));
            self.set_focus(next.map(|t| t.key), self.source, &mut out);
        }
        if self.capture.is_none() {
            // A reflow can put a different menu row under an unmoved pointer
            // without changing the enclosing target key or local position.
            if let Some((key, bounds)) = hovered
                && let Some(target) = self.target(key)
                && bounds != target.bounds
                && self.pointer.is_some_and(|p| self.hit(p) == Some(key))
            {
                self.hover = None;
            }
            self.refresh_hover(&mut out);
        }
        out
    }

    fn refresh_hover(&mut self, out: &mut Vec<(K, Event)>) {
        let next = self.pointer.and_then(|p| {
            let key = self.hit(p)?;
            Some((key, self.target(key)?.space.local(p)))
        });
        if next == self.hover {
            return;
        }
        if let Some(old) = self.hovered()
            && Some(old) != next.map(|(key, _)| key)
        {
            out.push((old, Event::Cancel));
        }
        self.hover = next;
        if let Some((key, local)) = next {
            out.push((key, Event::Move(local)));
        }
    }

    fn set_focus(&mut self, next: Option<K>, source: Option<Source>, out: &mut Vec<(K, Event)>) {
        self.source = next.and(source);
        if next == self.focus {
            return;
        }
        if let Some(old) = self.focus {
            out.push((old, Event::Focus(false)));
            if self.hovered() == Some(old) {
                self.hover = None;
            }
        }
        self.focus = next;
        if let Some(key) = next {
            out.push((key, Event::Focus(true)));
        }
    }

    /// Explicit focus, independent of hover. Ignore unavailable destinations
    /// and changes during a pointer gesture.
    pub fn focus(&mut self, key: Option<K>) -> Vec<(K, Event)> {
        let mut out = Vec::new();
        if self.capture.is_none() && key.is_none_or(|k| self.target(k).is_some()) {
            self.set_focus(key, self.source, &mut out);
            // Low-level Focus(false) clears hover as well. If the pointer
            // stayed over that control, restore its independent hover.
            self.refresh_hover(&mut out);
        }
        out
    }

    /// Clear a disconnected device's focus and preview. Other input sources,
    /// including an active pointer drag, are unaffected.
    pub fn disconnect(&mut self, source: Source) -> Vec<(K, Event)> {
        if self.source == Some(source) {
            self.focus(None)
        } else {
            Vec::new()
        }
    }

    fn destination(&self, direction: Direction) -> Option<K> {
        use Direction::*;
        let Some(current) = self.focus.and_then(|k| self.target(k)) else {
            let mut roots = self.targets.iter().filter(|t| t.scope.is_none());
            return if matches!(direction, Previous | Left | Up) {
                roots.next_back()
            } else {
                roots.next()
            }
            .map(|t| t.key);
        };
        if let Some(key) = current.neighbors[direction as usize]
            && self.target(key).is_some()
        {
            return Some(key);
        }
        let axis = match direction {
            Next | Previous => {
                let n = self.targets.len();
                let i = self.targets.iter().position(|t| t.key == current.key)?;
                return (1..=n)
                    .map(|step| {
                        let offset = if direction == Next { step } else { n - step };
                        &self.targets[(i + offset) % n]
                    })
                    .find(|t| t.scope == current.scope)
                    .map(|t| t.key);
            }
            Left => -Vec2::X,
            Right => Vec2::X,
            Up => -Vec2::Y,
            Down => Vec2::Y,
        };
        let origin = current.visible().center();
        self.targets
            .iter()
            .filter(|t| t.scope == current.scope)
            .filter_map(|t| {
                let delta = t.visible().center() - origin;
                let forward = delta.dot(axis);
                let across = delta.perp_dot(axis).abs();
                (forward > 0.).then_some((forward + 2. * across, t.key))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, key)| key)
    }

    /// Cycle in registration order or move toward a visible neighbor.
    /// Directional movement favors aligned centers and stops at an edge.
    pub fn navigate(&mut self, direction: Direction, source: Source) -> Vec<(K, Event)> {
        let mut out = Vec::new();
        if self.capture.is_none()
            && let Some(key) = self.destination(direction)
        {
            self.set_focus(Some(key), Some(source), &mut out);
            self.refresh_hover(&mut out);
        }
        out
    }

    /// Keyboard/controller actions. Only steps repeat. With no focus, the
    /// first action focuses the first root target before dispatching.
    pub fn action(&mut self, event: Event, source: Source, repeat: bool) -> Vec<(K, Event)> {
        let mut out = Vec::new();
        match event {
            Event::Cancel if !repeat => return self.route(event),
            _ if repeat && self.focus.is_none() => return out,
            Event::Step(n) if n != 0 => {}
            Event::Activate if !repeat => {}
            _ => return out,
        }
        if self.capture.is_none()
            && let Some(key) = self.focus.or_else(|| self.destination(Direction::Next))
        {
            self.set_focus(Some(key), Some(source), &mut out);
            out.push((key, event));
        }
        out
    }

    /// Root-space pointer input or a single keyboard action. Press clears
    /// logical focus. While captured only the owner receives movement and
    /// release, using its current transform even outside the viewport.
    /// Send Cancel on capture loss and Focus(false) on deactivation. The
    /// host should suppress inactive-window input and disarm held buttons.
    pub fn route(&mut self, event: Event) -> Vec<(K, Event)> {
        if event.position().is_some_and(|p| !p.is_finite()) {
            return self.route(Event::Cancel);
        }
        let mut out = Vec::new();
        match event {
            Event::Cancel | Event::Focus(false) => {
                self.pointer = None;
                let owner = self.capture.take().or(self.hovered());
                self.hover = None;
                if let Some(key) = owner
                    && Some(key) != self.focus
                {
                    out.push((key, Event::Cancel));
                }
                if event == Event::Focus(false) {
                    self.set_focus(None, None, &mut out);
                } else if let Some(key) = self.focus {
                    out.push((key, Event::Cancel));
                }
            }
            Event::Press(p) if self.capture.is_none() => {
                self.set_focus(None, None, &mut out);
                self.pointer = Some(p);
                self.capture = self.hit(p);
                if let Some(old) = self.hovered()
                    && self.capture != Some(old)
                {
                    out.push((old, Event::Cancel));
                }
                self.hover = self.capture.map(|key| {
                    let local = self.target(key).unwrap().space.local(p);
                    out.push((key, Event::Press(local)));
                    (key, local)
                });
            }
            Event::Release(_) if self.capture.is_none() => {}
            Event::Move(p) | Event::Release(p) => {
                self.pointer = Some(p);
                if let Some(key) = self.capture {
                    let target = self.target(key).unwrap();
                    let local = target.space.local(p);
                    if matches!(event, Event::Release(_)) {
                        if target.click && self.hit(p) != Some(key) {
                            self.hover = None;
                            out.push((key, Event::Cancel));
                        } else {
                            // The control sees only its local shape. Reconcile
                            // any hover under a clip/overlay after release.
                            self.hover = target.contains_local(local).then_some((key, local));
                            out.push((key, Event::Release(local)));
                        }
                        self.capture = None;
                    } else {
                        self.hover = target.contains(p).then_some((key, local));
                        out.push((key, Event::Move(local)));
                    }
                }
                if self.capture.is_none() {
                    self.refresh_hover(&mut out);
                }
            }
            Event::Activate | Event::Step(_) => return self.action(event, Source::Keyboard, false),
            Event::Focus(true) | Event::Press(_) => {}
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls::{GlassButton, GlassMenu, Slider};
    use Direction::*;
    use Source::*;

    const R: Rect = Rect::new(0., 0., 100., 30.);

    #[test]
    fn paint_order_clips_and_stable_pressed_shape() {
        let panel = Space::default().translated(Vec2::new(10., 20.)).clipped(R);
        let child = panel
            .translated(Vec2::new(10., 0.))
            .clipped(Rect::new(0., 0., 96., 30.));
        let button = Target::new(2, R)
            .space(child)
            .shape(Shape::Capsule)
            .click()
            .z(1);
        let background = Target::new(1, R).space(panel);
        let mut router = Router::default();
        assert!(router.update([button, background]).is_empty());
        assert_eq!(router.hit(Vec2::new(21., 21.)), Some(1));
        assert_eq!(router.hit(Vec2::new(112., 35.)), None);
        let p = Vec2::new(21., 35.);
        assert_eq!(router.hit(p), Some(2));
        let mut control = GlassButton::new("More");
        for (key, event) in router.route(Event::Press(p)) {
            assert_eq!(key, 2);
            assert_eq!(control.interact(R, event), None);
        }
        control.step(1.);
        assert!(!control.surface(R).contains(Vec2::new(1., 15.)));
        assert_eq!(router.hit(p), Some(2));
        let clicks = [Event::Release(p), Event::Release(p)]
            .into_iter()
            .flat_map(|e| router.route(e))
            .filter_map(|(_, e)| control.interact(R, e))
            .count();
        assert_eq!(clicks, 1);
        let top = Target::new(3, R).space(panel).z(1);
        assert_eq!(
            router.update([button, top]),
            [(2, Event::Cancel), (3, Event::Move(Vec2::new(11., 15.)))]
        );
        assert!(router.update([button, top]).is_empty());
        assert_eq!(
            router.update([button, top.enabled(false)])[0],
            (3, Event::Cancel)
        );
        assert_eq!(router.hovered(), Some(2));
    }

    #[test]
    fn menu_reflow_rechecks_a_stationary_pointer_without_a_commit() {
        let mut router = Router::default();
        let mut menu = GlassMenu::new(&["A", "B", "C"], 0);
        let p = Vec2::new(30., 25.);
        router.update([Target::new(1, R)]);
        for (_, e) in router.route(Event::Move(p)) {
            assert_eq!(menu.interact(R, e), None);
        }
        assert_eq!(menu.preview(), 2);
        let taller = Rect { height: 60., ..R };
        for (_, e) in router.update([Target::new(1, taller)]) {
            assert_eq!(menu.interact(taller, e), None);
        }
        assert_eq!((menu.preview(), menu.value()), (1, 0));
        assert!(router.update([Target::new(1, taller)]).is_empty());
    }

    #[test]
    fn a_new_overlay_or_clip_cancels_the_click_and_rechecks_hover() {
        let mut router = Router::default();
        let button = Target::new(1, R).click();
        let overlay = Target::new(2, R);
        let p = R.center();
        assert!(router.update([button]).is_empty());
        assert_eq!(router.route(Event::Press(p)), [(1, Event::Press(p))]);
        assert!(router.update([button, overlay]).is_empty());
        assert_eq!(router.route(Event::Move(p)), [(1, Event::Move(p))]);
        assert_eq!(
            router.route(Event::Release(p)),
            [(1, Event::Cancel), (2, Event::Move(p))]
        );
        assert_eq!(router.hovered(), Some(2));
        assert_eq!(
            router.update([button]),
            [(2, Event::Cancel), (1, Event::Move(p))]
        );
        assert_eq!(router.route(Event::Press(p)), [(1, Event::Press(p))]);
        let clip = Space::default().clipped(Rect::new(0., 0., 40., 30.));
        assert!(router.update([button.space(clip)]).is_empty());
        assert_eq!(router.route(Event::Release(p)), [(1, Event::Cancel)]);
        assert_eq!(router.hovered(), None);
    }

    #[test]
    fn drag_follows_current_scroll_and_scale_then_commits_once_outside() {
        let row = |scale, scroll: f32| {
            Target::new(1, R).space(
                Space::default()
                    .scaled(scale)
                    .translated(Vec2::splat(10.))
                    .clipped(R)
                    .translated(Vec2::new(-scroll, 0.)),
            )
        };
        let mut router = Router::default();
        let mut slider = Slider::new(0.);
        let mut commits = Vec::new();
        let mut send = |events: Vec<_>| {
            for (key, event) in events {
                assert_eq!(key, 1);
                commits.extend(slider.interact(R, event));
            }
        };
        send(router.update([row(1., 0.)]));
        send(router.route(Event::Press(Vec2::new(60., 25.))));
        send(router.update([row(2., 12.)]));
        let drag = router.route(Event::Move(Vec2::new(120., 50.)));
        assert_eq!(drag, [(1, Event::Move(Vec2::new(62., 15.)))]);
        send(drag);
        let end = Vec2::splat(500.);
        send(router.route(Event::Release(end)));
        send(router.route(Event::Release(end)));
        assert_eq!(commits, [1.]);
        assert_eq!(router.captured(), None);
    }

    #[test]
    fn exiting_mixer_row_cancels_before_another_target_can_receive_release() {
        let mut router = Router::default();
        let mut slider = Slider::new(0.25);
        let row = Target::new(1, R).scope(0).z(1);
        let chevron = Target::new(0, R);
        for cause in 0..5 {
            let p = R.center();
            for (key, e) in router
                .update([chevron, row])
                .into_iter()
                .chain(router.route(Event::Press(p)))
                .chain(router.route(Event::Move(Vec2::new(90., 15.))))
            {
                if key == 1 {
                    assert!(slider.interact(R, e).is_none());
                }
            }
            assert!(slider.pressed() && slider.preview() > 0.5);
            assert!(router.route(Event::Press(p)).is_empty());
            assert!(router.route(Event::Activate).is_empty());
            let events = match cause {
                0 => router.update([chevron, row.enabled(false)]),
                1 => router.update([chevron]),
                2 => router.update([
                    chevron,
                    row.space(Space::default().clipped(Rect::new(0., 40., 100., 10.))),
                ]),
                3 => router.route(Event::Cancel),
                _ => router.route(Event::Focus(false)),
            };
            assert_eq!(events[0], (1, Event::Cancel));
            for (key, e) in events {
                if key == 1 {
                    assert!(slider.interact(R, e).is_none());
                }
            }
            assert_eq!(slider.preview(), 0.25);
            assert!(!slider.pressed());
            assert!(router.route(Event::Release(p)).is_empty());
        }
    }

    #[test]
    fn scoped_navigation_skips_unavailable_rows_and_restores_chevron() {
        let mut router = Router::default();
        let at = |i, x, y| Target::new(i, Rect::new(x, y, 80., 30.));
        let home = at(0, 0., 0.);
        let chevron = at(1, 120., 0.).neighbor(Down, 2);
        let a = at(2, 0., 50.).scope(1).neighbor(Next, 3);
        let b = at(3, 0., 100.).scope(1).enabled(false);
        let c = at(4, 0., 150.).scope(1);
        assert!(router.update([home, chevron, a, b, c]).is_empty());
        for (direction, key) in [
            (Next, 0),
            (Right, 1),
            (Down, 2),
            (Next, 4),
            (Next, 2),
            (Previous, 4),
            (Up, 2),
        ] {
            let events = router.navigate(direction, Controller);
            assert_eq!(router.focused(), Some(key));
            assert!(events.iter().all(|(_, e)| matches!(e, Event::Focus(_))));
        }
        assert!(router.update([c, a, home, chevron]).is_empty());
        assert_eq!(router.focused(), Some(2));
        assert_eq!(
            router.update([c, home, chevron]),
            [(2, Event::Focus(false)), (4, Event::Focus(true))]
        );
        assert_eq!(
            router.update([home, chevron]),
            [(4, Event::Focus(false)), (1, Event::Focus(true))]
        );
        assert_eq!(
            router.update([home]),
            [(1, Event::Focus(false)), (0, Event::Focus(true))]
        );
    }

    #[test]
    fn logical_focus_can_leave_the_hovered_control() {
        let mut router = Router::default();
        let p = R.center();
        assert!(
            router
                .update([
                    Target::new(1, R),
                    Target::new(2, Rect::new(120., 0., 80., 30.))
                ])
                .is_empty()
        );
        assert_eq!(router.route(Event::Move(p)), [(1, Event::Move(p))]);
        assert_eq!(router.focus(Some(1)), [(1, Event::Focus(true))]);
        assert_eq!(
            router.navigate(Right, Keyboard),
            [
                (1, Event::Focus(false)),
                (2, Event::Focus(true)),
                (1, Event::Move(p))
            ]
        );
        assert_eq!((router.hovered(), router.focused()), (Some(1), Some(2)));
        assert!(router.route(Event::Move(p)).is_empty());
    }

    #[test]
    fn focus_and_repeat_are_separate_from_hover_and_committed_selection() {
        let mut router = Router::default();
        let mut menu = GlassMenu::new(&["A", "B", "C"], 0);
        let mut apply = |events: Vec<_>| {
            for (key, event) in events {
                if key == 0 {
                    menu.interact(R, event);
                }
            }
            (menu.focused(), menu.preview(), menu.value())
        };
        apply(router.update([
            Target::new(0, R),
            Target::new(1, Rect::new(120., 0., 80., 30.)),
        ]));
        apply(router.navigate(Next, Controller));
        apply(router.route(Event::Move(Vec2::new(135., 15.))));
        assert_eq!((router.hovered(), router.focused()), (Some(1), Some(0)));
        assert_eq!(
            apply(router.action(Event::Step(1), Controller, false)),
            (true, 1, 0)
        );
        assert_eq!(
            apply(router.action(Event::Step(1), Controller, true)),
            (true, 2, 0)
        );
        assert!(router.action(Event::Activate, Controller, true).is_empty());
        assert_eq!(
            apply(router.action(Event::Cancel, Controller, false)),
            (true, 0, 0)
        );
        apply(router.action(Event::Step(1), Controller, false));
        assert_eq!(
            apply(router.action(Event::Activate, Controller, false)),
            (true, 1, 1)
        );
        apply(router.action(Event::Step(1), Controller, false));
        assert!(router.disconnect(Keyboard).is_empty());
        assert_eq!(apply(router.disconnect(Controller)), (false, 1, 1));
        assert!(router.action(Event::Step(1), Controller, true).is_empty());
        apply(router.action(Event::Step(1), Keyboard, false));
        assert_eq!(apply(router.route(Event::Focus(false))), (false, 1, 1));
        assert_eq!(
            (router.hovered(), router.focused(), router.source()),
            (None, None, None)
        );
    }
}

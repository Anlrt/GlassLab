//! Declare a screen from host values, retain motion by key and dispatch input once.
//! Build on layout or model changes. Input is delivered between builds, never
//! during painting. See the standalone example in examples/declarative.rs.
mod form;
pub use form::{Fields, Form, Slot};
#[cfg(test)]
mod idle_tests;
#[cfg(test)]
mod tests;
mod widget;
use crate::{
    controls::Event,
    layout::{DuplicateKey, Item, Key, Layout, Placed, checked_index},
    optics::Rect,
    routing::{Direction, Router, Source, Target},
};
use std::{collections::HashMap, hash::Hash};
pub use widget::{Component, Widget};

/// A control can produce a transient preview, commit a change, or withdraw
/// a preview. Only commits should update persistent application state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Preview,
    Commit,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Toggle(bool),
    Number(f32),
    Index(usize),
    Action,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change<K = Key> {
    pub key: K,
    pub phase: Phase,
    pub value: Value,
}

/// A declaration in the panel's logical coordinates. A node is consumed
/// by [Ui::sync]. The key determines identity, never the slot in the array.
pub struct Node<'a, K = Key> {
    key: K,
    rect: Rect,
    widget: Widget<'a>,
    enabled: bool,
    input: bool,
    queued: bool,
    scope: Option<K>,
    neighbors: [Option<K>; 6],
    z: i32,
}
impl<'a, K: Copy> Node<'a, K> {
    pub fn new(key: K, rect: Rect, control: impl Into<Widget<'a>>) -> Self {
        let widget = control.into();
        Self {
            key,
            rect,
            enabled: widget.enabled(),
            widget,
            input: true,
            queued: true,
            scope: None,
            neighbors: [None; 6],
            z: 0,
        }
    }
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
    /// Preserve appearance while excluding an exiting control from routing.
    pub fn input_enabled(mut self, on: bool) -> Self {
        self.input = on;
        self
    }
    pub fn scope(mut self, anchor: K) -> Self {
        self.scope = Some(anchor);
        self
    }
    pub fn neighbor(mut self, direction: Direction, key: K) -> Self {
        self.neighbors[direction as usize] = Some(key);
        self
    }
    /// Override pointer priority for custom overlapping drawing.
    pub fn z(mut self, z: i32) -> Self {
        self.z = z;
        self
    }
    fn available(&self) -> bool {
        self.enabled
            && self.input
            && !self.widget.empty()
            && self.rect.width > 0.
            && self.rect.height > 0.
            && self.rect.center().is_finite()
    }
    fn target(&self) -> Target<K> {
        use Direction::*;
        let mut t = self.widget.target(self.key, self.rect).z(self.z);
        if let Some(scope) = self.scope {
            t = t.scope(scope);
        }
        for (dir, key) in [Next, Previous, Left, Right, Up, Down]
            .into_iter()
            .zip(self.neighbors)
        {
            if let Some(key) = key {
                t = t.neighbor(dir, key);
            }
        }
        t
    }
}
impl<'a> Node<'a, Key> {
    pub fn placed(slot: Placed, control: impl Into<Widget<'a>>) -> Self {
        Self::new(slot.key, slot.rect, control)
    }
}

/// A retained set of siblings in one coordinate system. Labels can borrow
/// from the host. The state contains no window, graphics device or clock.
pub struct Ui<'a, K = Key> {
    nodes: Vec<Node<'a, K>>,
    index: HashMap<K, usize>,
    router: Router<K>,
    changes: Vec<Change<K>>,
    // Rebuilt on declaration, then compacted in place as springs settle.
    active: Vec<usize>,
    routed: bool,
    dirty: bool,
}
impl<K> Default for Ui<'_, K> {
    fn default() -> Self {
        Self {
            nodes: Vec::new(),
            index: HashMap::new(),
            router: Router::default(),
            changes: Vec::new(),
            active: Vec::new(),
            routed: false,
            dirty: false,
        }
    }
}

impl<'a, K: Copy + Eq + Hash> Ui<'a, K> {
    /// Stage a new declaration and validate the keys before reconciling.
    /// On a duplicate, the previous controls, capture, focus and queued
    /// changes remain intact. Paths refer to the order in `nodes`.
    pub fn try_sync(
        &mut self,
        nodes: impl IntoIterator<Item = Node<'a, K>>,
        reduced: bool,
    ) -> Result<(), DuplicateKey<K>> {
        let nodes: Vec<_> = nodes.into_iter().collect();
        checked_index(nodes.iter().map(|n| n.key), |i| vec![i])?;
        self.sync(nodes, reduced);
        Ok(())
    }

    /// Apply a complete set of declarations. Existing values preserve their
    /// gesture. Changing a model value, range, choices or widget kind cancels
    /// that gesture. Missing controls are discarded at the end of the build.
    /// A duplicate key is a programming error. Use [Self::try_sync] to
    /// check dynamic declarations before applying them.
    pub fn sync(&mut self, nodes: impl IntoIterator<Item = Node<'a, K>>, reduced: bool) {
        let nodes = nodes.into_iter();
        self.nodes
            .reserve(nodes.size_hint().0.saturating_sub(self.nodes.len()));
        let mut count = 0;
        for node in nodes {
            self.declare(count, node, reduced);
            count += 1;
        }
        self.finish(count);
    }

    fn cancel_at(&mut self, i: usize) {
        let old = &self.nodes[i];
        if self.router.captured() == Some(old.key) {
            let events = self.router.route(Event::Cancel);
            self.deliver(events);
        } else if old.widget.pressed() || old.widget.value(true) != old.widget.value(false) {
            self.dispatch(i, Event::Cancel);
        }
    }
    /// Fast path for a host-driven value update with unchanged layout and
    /// style. A different value cancels a preview. This never emits a commit.
    /// Returns false for an absent control, invalid input or unchanged value.
    pub fn set_value(&mut self, key: K, value: Value) -> bool {
        let Some(&i) = self.index.get(&key) else {
            return false;
        };
        let widget = &self.nodes[i].widget;
        let old = widget.value(false);
        if old == value || !widget.accepts(value) {
            return false;
        }
        self.cancel_at(i);
        self.nodes[i].widget.set_value(value);
        self.wake(i);
        self.dirty = true;
        if matches!(self.nodes[i].widget, Widget::Menu(_)) {
            if self.router.focused() == Some(key) {
                self.dispatch(i, Event::Focus(true));
            }
            if self.router.invalidate_hover(key) {
                self.refresh();
            }
        }
        self.nodes[i].widget.value(false) != old
    }
    fn declare(&mut self, i: usize, mut node: Node<'a, K>, reduced: bool) {
        let key = node.key;
        // The common case is a stable order. No hashing or temporary map
        // is needed to reconcile those nodes, including large grids.
        if self.nodes.get(i).is_none_or(|old| old.key != key) {
            let at = if let Some(&j) = self.index.get(&key) {
                assert!(j >= i, "duplicate UI key at [{j}] and [{i}]");
                j
            } else {
                node.widget.configure(node.enabled, reduced);
                let j = self.nodes.len();
                self.nodes.push(node);
                self.swap_into(i, j);
                return;
            };
            self.swap_into(i, at);
        }
        let old = &self.nodes[i].widget;
        let replaced = std::mem::discriminant(old) != std::mem::discriminant(&node.widget);
        let changed = replaced || old.model_changed(&node.widget);
        if changed || !node.available() {
            self.cancel_at(i);
        }
        // Empty menus and selectors no longer accept events. Clear the old
        // selection cursor before replacing their labels, even for send().
        if !node.available() && self.nodes[i].available() {
            self.dispatch(i, Event::Focus(false));
        }
        let reset_input = replaced || (changed && matches!(node.widget, Widget::Menu(_)));
        if reset_input {
            self.router.invalidate_hover(key);
        }
        let prev = &mut self.nodes[i];
        prev.widget.reconcile(node.widget, changed);
        prev.rect = node.rect;
        prev.scope = node.scope;
        prev.neighbors = node.neighbors;
        prev.enabled = node.enabled;
        prev.input = node.input;
        prev.queued = true;
        prev.z = node.z;
        prev.widget.configure(prev.enabled, reduced);
        if reset_input && self.router.focused() == Some(key) && prev.available() {
            prev.widget.event(prev.rect, Event::Focus(true));
        }
    }
    fn swap_into(&mut self, i: usize, j: usize) {
        if i != j {
            self.nodes.swap(i, j);
            self.index.insert(self.nodes[j].key, j);
        }
        self.index.insert(self.nodes[i].key, i);
    }
    fn finish(&mut self, count: usize) {
        for i in count..self.nodes.len() {
            self.dispatch(i, Event::Cancel);
            self.index.remove(&self.nodes[i].key);
        }
        self.nodes.truncate(count);
        // A reflow can move retained nodes to different indices or change
        // the size of a held thumb. Check every declaration once.
        self.active.clear();
        self.active.extend(0..count);
        self.dirty = true;
        if self.routed {
            self.refresh();
        }
    }
    fn refresh(&mut self) {
        self.routed = true;
        if !self.dirty {
            return;
        }
        self.dirty = false;
        let targets = self
            .nodes
            .iter()
            .filter(|n| n.available())
            .map(Node::target);
        let events = self.router.update(targets);
        self.deliver(events);
    }
    fn wake(&mut self, i: usize) {
        if !self.nodes[i].queued {
            self.nodes[i].queued = true;
            self.active.push(i);
        }
    }
    fn dispatch(&mut self, i: usize, e: Event) {
        // Press, hover and focus can start motion without emitting a change.
        self.wake(i);
        let node = &mut self.nodes[i];
        if let Some((phase, value)) = node.widget.event(node.rect, e) {
            self.changes.push(Change {
                key: node.key,
                phase,
                value,
            });
        }
    }
    fn deliver(&mut self, events: Vec<(K, Event)>) {
        for (key, event) in events {
            if let Some(&i) = self.index.get(&key) {
                self.dispatch(i, event);
            }
        }
    }

    /// End transient animation without changing the model or the user's
    /// reduced-motion preference. Useful for paused editors.
    pub fn settle(&mut self, key: K) {
        if let Some(&i) = self.index.get(&key) {
            self.nodes[i].widget.settle();
            self.wake(i);
            self.dirty = true;
        }
    }
    /// Access an existing low-level control for specialized drawing.
    pub fn get<T: Component<'a>>(&self, key: K) -> Option<&T> {
        T::read(&self.nodes[*self.index.get(&key)?].widget)
    }
    pub fn bounds(&self, key: K) -> Option<Rect> {
        Some(self.nodes[*self.index.get(&key)?].rect)
    }
    pub fn len(&self) -> usize {
        self.nodes.len()
    }
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
    pub fn focused(&self) -> Option<K> {
        self.router.focused()
    }
    pub fn source(&self) -> Option<Source> {
        self.router.source()
    }
    pub fn captured(&self) -> Option<K> {
        self.router.captured()
    }
    pub fn hovered(&self) -> Option<K> {
        self.router.hovered()
    }

    /// Dispatch an event in panel-local points. Call this once per event,
    /// even if the host requests several drawings of the same state.
    pub fn input(&mut self, event: Event) {
        self.refresh();
        let events = self.router.route(event);
        self.deliver(events);
    }
    /// Escape hatch for hosts doing their own picking and capture. Use
    /// either send or input for a gesture, never both.
    pub fn send(&mut self, key: K, event: Event) {
        if let Some(&i) = self.index.get(&key)
            && (self.nodes[i].available() || matches!(event, Event::Cancel | Event::Focus(false)))
        {
            self.dispatch(i, event);
        }
    }
    pub fn focus(&mut self, key: Option<K>) {
        self.refresh();
        let events = self.router.focus(key);
        self.deliver(events);
    }
    pub fn navigate(&mut self, direction: Direction, source: Source) {
        self.refresh();
        let events = self.router.navigate(direction, source);
        self.deliver(events);
    }
    pub fn action(&mut self, event: Event, source: Source, repeat: bool) {
        self.refresh();
        let events = self.router.action(event, source, repeat);
        self.deliver(events);
    }
    pub fn disconnect(&mut self, source: Source) {
        let events = self.router.disconnect(source);
        self.deliver(events);
    }

    /// Consume changes in input order. Repainting never enqueues actions.
    pub fn drain(&mut self) -> std::vec::Drain<'_, Change<K>> {
        self.changes.drain(..)
    }
    /// Advance once and paint the final frame even when this returns false.
    /// With positive elapsed time only controls touched since the last frame
    /// or still in motion are visited after the first step of a build.
    pub fn step(&mut self, dt: f32) -> bool {
        if !dt.is_finite() || dt <= 0. {
            // A probe may report a held, settled lens as active or miss
            // a new focus response. Never use it to retire queued work.
            let mut moving = false;
            for n in &mut self.nodes {
                moving |= n.widget.step(n.rect, dt);
            }
            self.dirty |= !self.active.is_empty();
            return moving;
        }
        self.active.retain(|&i| {
            let n = &mut self.nodes[i];
            // Even the last step can move an overhanging hit target.
            self.dirty |= matches!(
                n.widget,
                Widget::Switch(_) | Widget::Slider(_) | Widget::Lens(_) | Widget::Segments(_)
            );
            n.queued = n.widget.step(n.rect, dt);
            n.queued
        });
        !self.active.is_empty()
    }
}

// The two nested builders record subtrees in preorder. Skip completed
// subtrees and descend into ancestors only when reporting a collision.
fn check_tree(
    keys: impl Iterator<Item = Key>,
    end: impl Fn(usize) -> usize,
) -> Result<(), DuplicateKey> {
    checked_index(keys, |target| {
        let mut path = vec![0];
        let mut i = 0;
        while i < target {
            let next = end(i);
            if target < next {
                path.push(0);
                i += 1;
            } else {
                *path.last_mut().unwrap() += 1;
                i = next;
            }
        }
        path
    })?;
    Ok(())
}

#[derive(Default)]
struct Staged<'a> {
    nodes: Vec<Node<'a>>,
    // Key and exclusive end of each declaration, including layout groups.
    tree: Vec<(Key, usize)>,
}

/// A scoped layout container used by [Ui::build] and [Ui::try_build].
pub struct Group<'b, 'a> {
    ui: &'b mut Ui<'a>,
    staged: Option<&'b mut Staged<'a>>,
    parent: Placed,
    count: usize,
    reduced: bool,
}
impl<'a> Ui<'a> {
    /// Like [Self::build], but reject duplicate keys across groups and
    /// controls before mutating the retained UI. Both paths count declarations
    /// (`group`, `node`, `add`), excluding unused layout slots.
    pub fn try_build(
        &mut self,
        bounds: Rect,
        reduced: bool,
        declare: impl FnOnce(&mut Group<'_, 'a>),
    ) -> Result<(), DuplicateKey> {
        let mut staged = Staged::default();
        declare(&mut Group {
            ui: self,
            staged: Some(&mut staged),
            parent: Placed::root(bounds),
            count: 0,
            reduced,
        });
        check_tree(staged.tree.iter().map(|entry| entry.0), |i| {
            staged.tree[i].1
        })?;
        self.sync(staged.nodes, reduced);
        Ok(())
    }

    /// Declare a screen from nested layout groups. All positions are relative
    /// to the same drawing root. Descendant keys are scoped to their parents.
    pub fn build(&mut self, bounds: Rect, reduced: bool, declare: impl FnOnce(&mut Group<'_, 'a>)) {
        let mut group = Group {
            ui: self,
            staged: None,
            parent: Placed::root(bounds),
            count: 0,
            reduced,
        };
        declare(&mut group);
        let count = group.count;
        self.finish(count);
    }
}
impl<'a> Group<'_, 'a> {
    pub fn place<const N: usize>(&self, layout: Layout, items: [Item; N]) -> [Placed; N] {
        layout.place(self.parent, items)
    }
    pub fn group(&mut self, parent: Placed, declare: impl FnOnce(&mut Self)) {
        let prev = std::mem::replace(&mut self.parent, parent);
        let at = self.staged.as_mut().map(|s| {
            let i = s.tree.len();
            s.tree.push((parent.key, 0));
            i
        });
        declare(self);
        if let (Some(i), Some(s)) = (at, self.staged.as_mut()) {
            s.tree[i].1 = s.tree.len();
        }
        self.parent = prev;
    }
    pub fn add(&mut self, slot: Placed, widget: impl Into<Widget<'a>>) -> Key {
        self.node(Node::placed(slot, widget))
    }
    pub fn node(&mut self, node: Node<'a>) -> Key {
        let key = node.key;
        if let Some(s) = &mut self.staged {
            s.tree.push((key, s.tree.len() + 1));
            s.nodes.push(node);
        } else {
            self.ui.declare(self.count, node, self.reduced);
        }
        self.count += 1;
        key
    }
}

#[cfg(feature = "drawing")]
mod drawing {
    use super::*;
    use crate::{
        controls::{GlassPanel, paint::paint_batch},
        view::{Canvas, Group as Layer},
    };
    impl<K: Copy + Eq + Hash> Ui<'_, K> {
        /// Batch base, optical and foreground work for independent peers.
        pub fn paint(&self, layer: &mut Layer<'_>) {
            paint_batch(layer, self.nodes.iter().map(|n| (n.widget.paint(), n.rect)));
        }
        /// Add custom foreground ink to retained surfaces using their current
        /// compressed visual bounds. Hit bounds remain stable.
        pub fn paint_with(
            &self,
            layer: &mut Layer<'_>,
            mut front: impl FnMut(K, &mut Canvas, Rect),
        ) {
            self.paint(layer);
            layer.content(|c| {
                for n in &self.nodes {
                    if let Widget::Surface(s) = &n.widget
                        && n.rect.width > 0.
                        && n.rect.height > 0.
                    {
                        front(n.key, c, s.visual_rect(n.rect));
                    }
                }
            });
        }
        /// Draw a parent panel, custom underlay and all declared siblings.
        pub fn panel(
            &self,
            layer: &mut Layer<'_>,
            rect: Rect,
            panel: GlassPanel,
            before: impl FnOnce(&mut Layer<'_>),
        ) {
            panel.draw(layer, rect, |g| {
                before(g);
                self.paint(g);
            });
        }
    }
}

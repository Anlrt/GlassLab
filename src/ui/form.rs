//! A short Rust syntax for forms. Building is synchronous. Only labels and
//! control state live across frames, never a borrow of an application value.
use super::{DuplicateKey, Node, Phase, Ui, Value, Widget, check_tree};
use crate::{
    controls::{
        GlassButton, GlassMenu, GlassSlider, GlassSwitch, GlassTile, SegmentedControl, Slider,
        Surface,
    },
    layout::{Align, Item, Key, Layout, Length, MeasureText, Placed},
    optics::{Material, Rect, Shape, Vec2},
};
use std::{collections::HashMap, hash::Hash, ops::RangeInclusive};

#[cfg(test)]
mod tests;

/// The host owns the model. Route input through `form.ui`, then build on a
/// commit or a model/layout change. Step and paint without rebuilding during
/// animation. Read the underlying controls for live previews.
#[derive(Default)]
pub struct Form<'a> {
    pub ui: Ui<'a>,
    cells: Vec<Cell<'a>>,
    pending: HashMap<Key, Pending>,
    items: Vec<Item>,
    placed: Vec<Placed>,
}

struct Pending {
    submitted: Option<Value>,
    value: Value,
    count: usize,
}

#[derive(Clone, Copy, Default)]
enum Extent {
    #[default]
    Auto,
    Fit,
    Fixed(f32),
    Fill(f32),
}
impl Extent {
    fn preferred(self, natural: f32) -> f32 {
        if let Self::Fixed(n) = self {
            n
        } else {
            natural
        }
    }
    fn length(self, natural: f32, expand: bool) -> Length {
        match self {
            Self::Auto if expand => Length::FILL,
            Self::Fill(w) => Length::flex(w),
            _ => Length::fixed(self.preferred(natural)),
        }
    }
}
#[derive(Default)]
struct Spec {
    key: Key,
    size: [Extent; 2],
    natural: Vec2,
    #[cfg(feature = "drawing")]
    label_width: f32,
    bound: Option<Value>,
    reduce: bool,
    // Preorder. Jump over a whole subtree to reach the next sibling.
    end: usize,
}
struct Cell<'a> {
    spec: Spec,
    layout: Option<Layout>,
    node: Option<Node<'a>>,
    label: &'a str,
    bounds: Rect,
}

impl Cell<'_> {
    fn preferred(&self) -> Vec2 {
        let s = &self.spec;
        Vec2::new(
            s.size[0].preferred(s.natural.x),
            s.size[1].preferred(s.natural.y),
        )
    }
    fn item(&self) -> Item {
        let s = &self.spec;
        Item::new(s.key)
            .width(s.size[0].length(s.natural.x, true))
            .height(s.size[1].length(s.natural.y, false))
    }
}
fn children<'b>(cells: &'b [Cell<'_>], i: usize) -> impl Iterator<Item = usize> + 'b {
    let end = cells[i].spec.end;
    std::iter::successors((i + 1 < end).then_some(i + 1), move |&j| {
        let next = cells[j].spec.end;
        (next < end).then_some(next)
    })
}

/// A layout or control declaration. Size modifiers use logical points.
/// Call `key` to keep a handle for advanced routing or custom painting.
pub struct Slot<'b, T> {
    spec: &'b mut Spec,
    control: &'b mut T,
    commits: usize,
}
impl<T> Slot<'_, T> {
    pub fn key(&self) -> Key {
        self.spec.key
    }
    pub fn animated(self, on: bool) -> Self {
        self.spec.reduce = !on;
        self
    }
    pub fn changed(&self) -> bool {
        self.commits != 0
    }
    /// Several activations between builds are reported in the same response.
    pub fn commits(&self) -> usize {
        self.commits
    }
    pub fn width(self, width: f32) -> Self {
        self.spec.size[0] = Extent::Fixed(width.max(0.));
        self
    }
    pub fn height(self, height: f32) -> Self {
        self.spec.size[1] = Extent::Fixed(height.max(0.));
        self
    }
    pub fn size(self, width: f32, height: f32) -> Self {
        self.width(width).height(height)
    }
    pub fn fill(self) -> Self {
        self.spec.size = [Extent::Fill(1.); 2];
        self
    }
    pub fn fill_width(self, weight: f32) -> Self {
        self.spec.size[0] = Extent::Fill(weight);
        self
    }
    pub fn fill_height(self, weight: f32) -> Self {
        self.spec.size[1] = Extent::Fill(weight);
        self
    }
    pub fn fit(self) -> Self {
        self.spec.size = [Extent::Fit; 2];
        self
    }
    /// Customize the typed low-level control without losing the binding.
    pub fn style(self, apply: impl FnOnce(T) -> T) -> Self
    where
        T: Clone,
    {
        *self.control = apply(self.control.clone());
        self
    }
}
impl Slot<'_, Layout> {
    pub fn gap(self, points: f32) -> Self {
        self.style(|l| l.gap(points))
    }
    pub fn padding(self, points: f32) -> Self {
        self.style(|l| l.padding(points))
    }
    pub fn insets(self, left: f32, top: f32, right: f32, bottom: f32) -> Self {
        self.style(|l| l.insets(left, top, right, bottom))
    }
    pub fn align(self, x: Align, y: Align) -> Self {
        self.style(|l| l.align(x, y))
    }
}
macro_rules! slider_options {
    ($ty:ty) => {
        impl Slot<'_, $ty> {
            pub fn range(self, range: RangeInclusive<f32>) -> Self {
                self.style(|s| s.range(range))
            }
            pub fn increment(self, step: f32) -> Self {
                self.style(|s| s.increment(step))
            }
        }
    };
}
slider_options!(Slider);
slider_options!(GlassSlider);
macro_rules! paint_options {
    ($method:ident, $arg:ty, $($ty:ty),+) => {$(
        impl Slot<'_, $ty> {
            pub fn $method(self, value:$arg) -> Self {
                self.style(|s|s.$method(value))
            }
        }
    )+}
}
paint_options!(
    material,
    Material,
    GlassButton<'_>,
    GlassSwitch,
    GlassSlider
);
paint_options!(
    accent,
    u32,
    Slider,
    GlassSlider,
    GlassButton<'_>,
    GlassTile<'_>
);
paint_options!(shape, Shape, GlassButton<'_>, Surface);
paint_options!(interactive_with, Material, GlassButton<'_>, Surface);
impl Slot<'_, GlassSlider> {
    pub fn interactive(self) -> Self {
        self.style(GlassSlider::interactive)
    }
}
#[cfg(feature = "drawing")]
impl Slot<'_, SegmentedControl<'_>> {
    pub fn on_glass(self) -> Self {
        self.style(SegmentedControl::on_glass)
    }
}
impl Slot<'_, GlassButton<'_>> {
    pub fn interactive(self) -> Self {
        self.style(GlassButton::interactive)
    }
    pub fn clicked(&self) -> bool {
        self.changed()
    }
}
impl Slot<'_, Surface> {
    pub fn interactive(self) -> Self {
        self.style(Surface::interactive)
    }
    pub fn clicked(&self) -> bool {
        self.changed()
    }
}
impl<'a> Slot<'_, GlassTile<'a>> {
    pub fn status(self, off: &'a str, on: &'a str) -> Self {
        self.style(|tile| tile.status(off, on))
    }
}

impl<'a> Form<'a> {
    /// True if the next declaration can apply a user action.
    pub fn has_commits(&mut self) -> bool {
        self.ui.changes.retain(|c| c.phase == Phase::Commit);
        !self.ui.changes.is_empty()
    }
    /// Route a raw event and discard transient messages. A true return asks
    /// the host to build once, before the next change of model or layout.
    pub fn input(&mut self, event: crate::controls::Event) -> bool {
        self.ui.input(event);
        self.has_commits()
    }

    /// Build an implicit column with an eight point gap. Use stable IDs for
    /// dynamic siblings. Rebuilding twice cannot repeat an activation.
    pub fn build<R>(
        &mut self,
        bounds: Rect,
        reduced: bool,
        f: impl FnOnce(&mut Fields<'_, 'a>) -> R,
    ) -> R {
        self.declare(bounds, reduced, None, f)
    }

    /// Validate every group and control before replacing the retained form.
    /// A duplicate leaves the old layout, UI and queued commits available
    /// for retry. The callback runs once and can mutate host values before
    /// validation. Bind a draft and publish it only on success when needed.
    pub fn try_build<R>(
        &mut self,
        bounds: Rect,
        reduced: bool,
        f: impl FnOnce(&mut Fields<'_, 'a>) -> R,
    ) -> Result<R, DuplicateKey> {
        self.try_declare(bounds, reduced, None, f)
    }

    /// As in [Self::build], using host text metrics for intrinsic label sizes.
    pub fn measured<R>(
        &mut self,
        bounds: Rect,
        reduced: bool,
        metrics: &dyn MeasureText,
        scale: f32,
        f: impl FnOnce(&mut Fields<'_, 'a>) -> R,
    ) -> R {
        self.declare(bounds, reduced, Some((metrics, scale)), f)
    }

    /// Checked counterpart to [Self::measured]. See [Self::try_build] for
    /// the boundary between retained state and host bindings.
    pub fn try_measured<R>(
        &mut self,
        bounds: Rect,
        reduced: bool,
        metrics: &dyn MeasureText,
        scale: f32,
        f: impl FnOnce(&mut Fields<'_, 'a>) -> R,
    ) -> Result<R, DuplicateKey> {
        self.try_declare(bounds, reduced, Some((metrics, scale)), f)
    }

    fn try_declare<R>(
        &mut self,
        bounds: Rect,
        reduced: bool,
        metrics: Option<(&dyn MeasureText, f32)>,
        f: impl FnOnce(&mut Fields<'_, 'a>) -> R,
    ) -> Result<R, DuplicateKey> {
        self.collect_pending();
        let previous = std::mem::take(&mut self.cells);
        let result = self.fields(bounds, metrics, f);
        // Skip the synthetic column. Its children are top-level declarations.
        let cells = &self.cells[1..];
        if let Err(error) = check_tree(cells.iter().map(|c| c.spec.key), |i| cells[i].spec.end - 1)
        {
            self.cells = previous;
            return Err(error);
        }
        self.apply(reduced);
        Ok(result)
    }

    fn declare<R>(
        &mut self,
        bounds: Rect,
        reduced: bool,
        metrics: Option<(&dyn MeasureText, f32)>,
        f: impl FnOnce(&mut Fields<'_, 'a>) -> R,
    ) -> R {
        self.collect_pending();
        let result = self.fields(bounds, metrics, f);
        self.apply(reduced);
        result
    }

    fn collect_pending(&mut self) {
        self.pending.clear();
        // Retire events only once the declaration has been accepted.
        for change in self.ui.changes.iter().filter(|c| c.phase == Phase::Commit) {
            let item = self.pending.entry(change.key).or_insert(Pending {
                submitted: None,
                value: change.value,
                count: 0,
            });
            item.value = change.value;
            item.count += 1;
        }
        if !self.pending.is_empty() {
            for cell in &self.cells {
                if let Some(item) = self.pending.get_mut(&cell.spec.key) {
                    item.submitted = cell.spec.bound;
                }
            }
        }
    }

    fn fields<R>(
        &mut self,
        bounds: Rect,
        metrics: Option<(&dyn MeasureText, f32)>,
        f: impl FnOnce(&mut Fields<'_, 'a>) -> R,
    ) -> R {
        self.cells.clear();
        self.cells.push(Cell {
            spec: Spec::default(),
            layout: Some(Layout::column().gap(8.)),
            node: None,
            label: "",
            bounds,
        });
        let result = f(&mut Fields {
            cells: &mut self.cells,
            pending: &mut self.pending,
            previous: &self.ui,
            metrics,
            parent: Key::ROOT,
            next: None,
            index: 0,
            enabled: true,
        });
        self.cells[0].spec.end = self.cells.len();
        result
    }

    fn apply(&mut self, reduced: bool) {
        self.arrange();
        let mut count = 0;
        for cell in &mut self.cells {
            let Some(mut node) = cell.node.take() else {
                continue;
            };
            let mut r = cell.bounds;
            if !cell.label.is_empty() {
                if matches!(node.widget, Widget::Switch(_)) {
                    r.width = r.width.min(r.height * 2.8125);
                    r.x += cell.bounds.width - r.width;
                } else {
                    let top = r.height.min(26.);
                    r.y += top;
                    r.height -= top;
                }
            }
            node.rect = r;
            self.ui.declare(count, node, reduced || cell.spec.reduce);
            count += 1;
        }
        self.ui.finish(count);
        // Reconciliation can emit cancellation or hover events, never actions.
        // Previews remain available through the typed control accessors.
        self.ui.changes.clear();
    }

    fn arrange(&mut self) {
        let cells = &mut self.cells;
        for i in (0..cells.len()).rev() {
            if let Some(layout) = cells[i].layout {
                cells[i].spec.natural =
                    layout.measure(children(cells, i).map(|j| cells[j].preferred()));
            }
        }
        for i in 0..cells.len() {
            let Some(layout) = cells[i].layout else {
                continue;
            };
            self.items.clear();
            self.items
                .extend(children(cells, i).map(|j| cells[j].item()));
            let parent = Placed::root(cells[i].bounds);
            self.placed.resize(self.items.len(), parent);
            layout.place_slice(parent, &self.items, &mut self.placed);
            let mut child = i + 1;
            for slot in &self.placed {
                cells[child].bounds = slot.rect;
                cells[child].spec.reduce |= cells[i].spec.reduce;
                child = cells[child].spec.end;
            }
        }
    }
}

/// A scoped Rust declaration. Automatic keys follow sibling position, not text.
pub struct Fields<'b, 'a> {
    cells: &'b mut Vec<Cell<'a>>,
    pending: &'b mut HashMap<Key, Pending>,
    previous: &'b Ui<'a>,
    metrics: Option<(&'b dyn MeasureText, f32)>,
    parent: Key,
    next: Option<Key>,
    index: usize,
    enabled: bool,
}

// Every binding consumes its queued commit at most once. Do not apply a
// delayed action to a different widget reusing the same key.
macro_rules! bound {
    ($this:ident, $kind:ident, $value:ident, $slot:ident, $label:expr, $size:expr, $make:expr) => {{
        let key = $this.next_key();
        let change = $this.pending.remove(&key).filter(|item| {
            item.submitted == Some(Value::$value(*$slot))
                && $this.enabled
                && matches!($this.previous_widget(key), Some(Widget::$kind(_)))
        });
        let mut commits = 0;
        if let Some(Pending {
            value: Value::$value(v),
            count,
            ..
        }) = change
        {
            *$slot = v;
            commits = count;
        }
        let node = Node::new(key, Rect::new(0., 0., 0., 0.), $make).enabled($this.enabled);
        let cell = $this.push(key, $size, $label, Some(node), None);
        cell.spec.bound = Some(Value::$value(*$slot));
        let Widget::$kind(control) = &mut cell.node.as_mut().unwrap().widget else {
            unreachable!()
        };
        Slot {
            spec: &mut cell.spec,
            control,
            commits,
        }
    }};
}
macro_rules! action {
    ($this:ident,$kind:ident,$size:expr,$make:expr) => {{
        let key = $this.next_key();
        let commits = $this
            .pending
            .remove(&key)
            .filter(|_| {
                $this.enabled && matches!($this.previous_widget(key), Some(Widget::$kind(_)))
            })
            .map_or(0, |event| event.count);
        let node = Node::new(key, Rect::new(0., 0., 0., 0.), $make).enabled($this.enabled);
        let cell = $this.push(key, $size, "", Some(node), None);
        let Widget::$kind(control) = &mut cell.node.as_mut().unwrap().widget else {
            unreachable!()
        };
        Slot {
            spec: &mut cell.spec,
            control,
            commits,
        }
    }};
}
impl<'a> Fields<'_, 'a> {
    fn previous_widget(&self, key: Key) -> Option<&Widget<'a>> {
        Some(&self.previous.nodes[*self.previous.index.get(&key)?].widget)
    }
    fn text_width(&self, label: &str, size: f32) -> f32 {
        if label.is_empty() {
            return 0.;
        }
        self.metrics.map_or_else(
            || label.chars().count() as f32 * size * 0.62,
            |(m, s)| m.measure_text(label, size, true, s).x,
        )
    }
    fn next_key(&mut self) -> Key {
        let i = self.index;
        self.index += 1;
        self.next
            .take()
            .unwrap_or_else(|| self.parent.child(("slot", i)))
    }
    /// Name the next control or group within this parent, e.g. a list item.
    pub fn id(&mut self, id: impl Hash) -> &mut Self {
        self.key(self.parent.child(id))
    }
    /// Use a precomputed absolute key, even when moving between groups.
    pub fn key(&mut self, key: Key) -> &mut Self {
        self.next = Some(key);
        self
    }
    /// Disable input for a group without removing it from layout.
    pub fn enabled(&mut self, on: bool, f: impl FnOnce(&mut Self)) {
        let previous = self.enabled;
        self.enabled &= on;
        f(self);
        self.enabled = previous;
    }
    fn push(
        &mut self,
        key: Key,
        natural: Vec2,
        label: &'a str,
        node: Option<Node<'a>>,
        layout: Option<Layout>,
    ) -> &mut Cell<'a> {
        let end = self.cells.len() + 1;
        #[cfg(feature = "drawing")]
        let label_width = self.text_width(label, 18.);
        self.cells.push(Cell {
            spec: Spec {
                key,
                natural,
                #[cfg(feature = "drawing")]
                label_width,
                end,
                ..Default::default()
            },
            layout,
            node,
            label,
            bounds: Rect::new(0., 0., 0., 0.),
        });
        self.cells.last_mut().unwrap()
    }
    fn group(&mut self, layout: Layout, f: impl FnOnce(&mut Self)) -> Slot<'_, Layout> {
        let key = self.next_key();
        let i = self.cells.len();
        self.push(key, Vec2::ZERO, "", None, Some(layout));
        let state = (self.parent, self.index);
        self.parent = key;
        self.index = 0;
        f(self);
        (self.parent, self.index) = state;
        self.next = None;
        self.cells[i].spec.end = self.cells.len();
        let cell = &mut self.cells[i];
        Slot {
            spec: &mut cell.spec,
            control: cell.layout.as_mut().unwrap(),
            commits: 0,
        }
    }
    pub fn row(&mut self, f: impl FnOnce(&mut Self)) -> Slot<'_, Layout> {
        self.group(Layout::row().gap(8.).align(Align::Start, Align::Center), f)
    }
    pub fn column(&mut self, f: impl FnOnce(&mut Self)) -> Slot<'_, Layout> {
        self.group(Layout::column().gap(8.), f)
    }
    /// Overlay siblings in the same optical plane. The last peer wins a hit.
    pub fn stack(&mut self, f: impl FnOnce(&mut Self)) -> Slot<'_, Layout> {
        self.group(Layout::overlay(), f)
    }
    /// Flexible by default. Use width or height for a fixed gap.
    pub fn spacer(&mut self) -> Slot<'_, Layout> {
        self.group(Layout::overlay(), |_| {}).fill()
    }
    pub fn button(&mut self, label: &'a str) -> Slot<'_, GlassButton<'a>> {
        let size = Vec2::new(40. + self.text_width(label, 17.), 44.);
        action!(self, Button, size, GlassButton::new(label))
    }
    pub fn surface(&mut self, style: Surface) -> Slot<'_, Surface> {
        action!(self, Surface, Vec2::splat(48.), style)
    }
    pub fn tile(&mut self, label: &'a str, on: &mut bool) -> Slot<'_, GlassTile<'a>> {
        let size = Vec2::new(94. + self.text_width(label, 18.), 72.);
        bound!(self, Tile, Toggle, on, "", size, GlassTile::new(label, *on))
    }
    pub fn toggle(&mut self, label: &'a str, on: &mut bool) -> Slot<'_, GlassSwitch> {
        let size = Vec2::new(
            if label.is_empty() {
                90.
            } else {
                104. + self.text_width(label, 18.)
            },
            32.,
        );
        bound!(self, Switch, Toggle, on, label, size, GlassSwitch::new(*on))
    }
    pub fn slider(&mut self, label: &'a str, value: &mut f32) -> Slot<'_, Slider> {
        let size = Vec2::new(
            180_f32.max(self.text_width(label, 18.)),
            if label.is_empty() { 32. } else { 58. },
        );
        bound!(
            self,
            Slider,
            Number,
            value,
            label,
            size,
            Slider::new(*value)
        )
    }
    pub fn glass_slider(&mut self, label: &'a str, value: &mut f32) -> Slot<'_, GlassSlider> {
        let size = Vec2::new(
            210_f32.max(self.text_width(label, 18.)),
            if label.is_empty() { 52. } else { 78. },
        );
        bound!(
            self,
            Lens,
            Number,
            value,
            label,
            size,
            GlassSlider::new(*value)
        )
    }
    pub fn segments(
        &mut self,
        labels: &'a [&'a str],
        value: &mut usize,
    ) -> Slot<'_, SegmentedControl<'a>> {
        self.reject_changed_options(labels);
        let width = labels
            .iter()
            .map(|s| self.text_width(s, 18.) + 32.)
            .fold(0., f32::max);
        let size = Vec2::new(width * labels.len() as f32, 50.);
        bound!(
            self,
            Segments,
            Index,
            value,
            "",
            size,
            SegmentedControl::new(labels, *value)
        )
    }
    fn reject_changed_options(&mut self, labels: &[&str]) {
        if self.pending.is_empty() {
            return;
        }
        let key = self
            .next
            .unwrap_or_else(|| self.parent.child(("slot", self.index)));
        let changed = match self.previous_widget(key) {
            Some(Widget::Menu(c)) => c.choices() != labels,
            Some(Widget::Segments(c)) => c.choices() != labels,
            _ => false,
        };
        if changed {
            self.pending.remove(&key);
        }
    }
    pub fn menu(&mut self, labels: &'a [&'a str], value: &mut usize) -> Slot<'_, GlassMenu<'a>> {
        self.reject_changed_options(labels);
        let width = labels
            .iter()
            .map(|s| self.text_width(s, 18.) + 60.)
            .fold(0., f32::max);
        let size = Vec2::new(width, labels.len() as f32 * 54.);
        bound!(
            self,
            Menu,
            Index,
            value,
            "",
            size,
            GlassMenu::new(labels, *value)
        )
    }
}

#[cfg(feature = "drawing")]
impl Form<'_> {
    pub fn paint(&self, layer: &mut crate::view::Group<'_>) {
        self.paint_labels(layer);
        self.ui.paint(layer);
    }
    /// Render custom surface content (such as icons) above the shared glass.
    pub fn paint_with(
        &self,
        layer: &mut crate::view::Group<'_>,
        front: impl FnMut(Key, &mut crate::view::Canvas, Rect),
    ) {
        self.paint_labels(layer);
        self.ui.paint_with(layer, front);
    }
    fn paint_labels(&self, layer: &mut crate::view::Group<'_>) {
        use crate::view::Ink;
        layer.content(|c| {
            for cell in &self.cells {
                if cell.label.is_empty() {
                    continue;
                }
                let Some(&i) = self.ui.index.get(&cell.spec.key) else {
                    continue;
                };
                let node = &self.ui.nodes[i];
                let r = cell.bounds;
                let switch = matches!(node.widget, Widget::Switch(_));
                let width = if switch {
                    node.rect.x - r.x - 10.
                } else {
                    r.width
                };
                if width <= 0. || r.height <= 0. {
                    continue;
                }
                let y = if switch { r.center().y } else { r.y + 10. };
                let text = cell.spec.label_width.max(1.);
                let size = 18. * (width / text).min(1.);
                c.text(
                    cell.label,
                    [r.x, y],
                    size,
                    Ink(0xf4faff, if node.enabled { 1. } else { 0.42 }),
                    true,
                    0.,
                );
            }
        });
    }
    /// Describe the form in panel-local coordinates, then paint within this panel.
    pub fn panel(
        &self,
        layer: &mut crate::view::Group<'_>,
        rect: Rect,
        panel: crate::controls::GlassPanel,
        before: impl FnOnce(&mut crate::view::Group<'_>),
    ) {
        panel.draw(layer, rect, |g| {
            before(g);
            self.paint(g);
        });
    }
}

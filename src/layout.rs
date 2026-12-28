//! Allocation-free layout in logical points. Hosts choose the font source
//! explicitly and apply the device scale only when measuring or painting.
use crate::optics::{Rect, Vec2};
use std::hash::{DefaultHasher, Hash, Hasher};

/// Supply a host measurer or use view::TextMetrics with the drawing feature.
pub trait MeasureText {
    fn measure_text(&self, text: &str, size: f32, bold: bool, scale: f32) -> Vec2;
}

/// A path of local identities. Stable across frames within the same process.
/// Keep persistent application identifiers separately.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Key(u64);
impl Key {
    pub const ROOT: Self = Self(0);
    pub fn child(self, id: impl Hash) -> Self {
        self.join(Self::local(id))
    }
    fn local(id: impl Hash) -> Self {
        let mut h = DefaultHasher::new();
        id.hash(&mut h);
        Self(h.finish())
    }
    fn join(self, id: Key) -> Self {
        let mut h = DefaultHasher::new();
        self.hash(&mut h);
        id.hash(&mut h);
        Self(h.finish())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Length {
    min: f32,
    max: f32,
    weight: f32,
}
impl Length {
    pub fn fixed(size: f32) -> Self {
        let size = size.max(0.);
        Self {
            min: size,
            max: size,
            weight: 0.,
        }
    }
    pub const FILL: Self = Self {
        min: 0.,
        max: f32::INFINITY,
        weight: 1.,
    };
    /// Divide the space remaining after all minima proportionally.
    pub fn flex(weight: f32) -> Self {
        Self {
            weight: weight.max(0.),
            ..Self::FILL
        }
    }
    pub fn limits(self, min: f32, max: f32) -> Self {
        let min = min.max(0.);
        let max = max.max(min);
        if self.weight == 0. {
            return Self::fixed(self.min.clamp(min, max));
        }
        Self { min, max, ..self }
    }
    fn fit(self, space: f32) -> f32 {
        space.clamp(self.min, self.max)
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Item {
    id: Key,
    size: [Length; 2],
    margin: f32,
    overflow: f32,
}
impl Item {
    pub fn new(id: impl Hash) -> Self {
        Self {
            id: Key::local(id),
            size: [Length::FILL; 2],
            margin: 0.,
            overflow: 0.,
        }
    }
    pub fn width(mut self, width: Length) -> Self {
        self.size[0] = width;
        self
    }
    pub fn height(mut self, height: Length) -> Self {
        self.size[1] = height;
        self
    }
    pub fn fixed(self, size: Vec2) -> Self {
        self.width(Length::fixed(size.x))
            .height(Length::fixed(size.y))
    }
    /// Extra input area around this item, independent of the optical margin.
    pub fn hit_margin(mut self, margin: f32) -> Self {
        self.margin = margin.max(0.);
        self
    }
    pub fn optical_overflow(mut self, overflow: f32) -> Self {
        self.overflow = overflow.max(0.);
        self
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub key: Key,
    /// Relative to the parent's top left, including padding.
    pub local: Rect,
    /// Absolute layout, input and paint bounds respectively.
    pub rect: Rect,
    pub hit: Rect,
    pub visual: Rect,
}
impl Placed {
    pub fn root(rect: Rect) -> Self {
        Self {
            key: Key::ROOT,
            local: rect,
            rect,
            hit: rect,
            visual: rect,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Align {
    Start,
    Center,
    End,
}
impl Align {
    fn offset(self, space: f32) -> f32 {
        space.max(0.)
            * match self {
                Self::Start => 0.,
                Self::Center => 0.5,
                Self::End => 1.,
            }
    }
}
#[derive(Clone, Copy, Debug)]
enum Flow {
    Row,
    Column,
    Overlay,
}

/// Pack children in source order. When minima plus gaps exceed the available
/// space, preserve the minima and overflow towards the end. Clipping is a
/// separate host decision, and shadows never consume layout or hit space.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    flow: Flow,
    padding: [f32; 4],
    gap: f32,
    align: [Align; 2],
}
impl Layout {
    pub fn row() -> Self {
        Self {
            flow: Flow::Row,
            padding: [0.; 4],
            gap: 0.,
            align: [Align::Start; 2],
        }
    }
    pub fn column() -> Self {
        Self {
            flow: Flow::Column,
            ..Self::row()
        }
    }
    pub fn overlay() -> Self {
        Self {
            flow: Flow::Overlay,
            ..Self::row()
        }
    }
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap.max(0.);
        self
    }
    pub fn padding(self, amount: f32) -> Self {
        self.insets(amount, amount, amount, amount)
    }
    pub fn insets(mut self, left: f32, top: f32, right: f32, bottom: f32) -> Self {
        self.padding = [left, top, right, bottom].map(|n| n.max(0.));
        self
    }
    pub fn align(mut self, x: Align, y: Align) -> Self {
        self.align = [x, y];
        self
    }
    pub fn place<const N: usize>(self, parent: Placed, items: [Item; N]) -> [Placed; N] {
        let [x, y, right, bottom] = self.padding;
        let space = [
            (parent.rect.width - x - right).max(0.),
            (parent.rect.height - y - bottom).max(0.),
        ];
        let stack = matches!(self.flow, Flow::Overlay);
        let axis = usize::from(matches!(self.flow, Flow::Column));
        let mut sizes = items.map(|item| [item.size[0].fit(space[0]), item.size[1].fit(space[1])]);
        let mut cursor = 0.;
        if !stack {
            let mut free = space[axis] - self.gap * N.saturating_sub(1) as f32;
            let mut weights = items.map(|i| i.size[axis].weight);
            for (s, item) in sizes.iter_mut().zip(&items) {
                s[axis] = item.size[axis].min;
                free -= s[axis];
            }
            // Each extra iteration removes at least one capped child.
            while free > 0. {
                let total = weights.iter().sum::<f32>();
                if total <= 0. {
                    break;
                }
                let mut capped = false;
                let unit = free / total;
                for i in 0..N {
                    if weights[i] == 0. {
                        continue;
                    }
                    let limit = items[i].size[axis].max - sizes[i][axis];
                    let share = unit * weights[i];
                    sizes[i][axis] += share.min(limit);
                    free -= share.min(limit);
                    if limit <= share {
                        weights[i] = 0.;
                        capped = true;
                    }
                }
                if !capped {
                    break;
                }
            }
            cursor = self.align[axis].offset(free);
        }
        std::array::from_fn(|i| {
            let item = items[i];
            debug_assert!(
                !items[..i].iter().any(|s| s.id == item.id),
                "duplicate sibling layout key"
            );
            let [w, h] = sizes[i];
            let mut pos = [
                self.align[0].offset(space[0] - w),
                self.align[1].offset(space[1] - h),
            ];
            if !stack {
                pos[axis] = cursor;
                cursor += sizes[i][axis] + self.gap;
            }
            let local = Rect::new(x + pos[0], y + pos[1], w, h);
            let rect = Rect::new(parent.rect.x + local.x, parent.rect.y + local.y, w, h);
            let grow = |d: f32| {
                if w > 0. && h > 0. {
                    Rect::new(rect.x - d, rect.y - d, w + 2. * d, h + 2. * d)
                } else {
                    rect
                }
            };
            Placed {
                key: parent.key.join(item.id),
                local,
                rect,
                hit: grow(item.margin),
                visual: grow(item.overflow),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_scopes_survive_reordering_and_scale() {
        for scale in [1., 1.25, 1.5, 2.] {
            let root = Placed::root(Rect::new(8., 12., 800. * scale / scale, 80.));
            let row = Layout::row().gap(20.).padding(10.);
            let [a, b] = row.place(root, [Item::new("a"), Item::new("b")]);
            let [b2, a2] = row.place(root, [Item::new("b"), Item::new("a")]);
            assert_eq!((a.key, b.key), (a2.key, b2.key));
            assert_eq!(a.key, root.key.child("a"));
            let icon = |p| {
                Layout::overlay()
                    .padding(4.)
                    .align(Align::End, Align::Center)
                    .place(
                        p,
                        [Item::new(1).fixed(Vec2::splat(22.)).optical_overflow(6.)],
                    )[0]
            };
            assert_ne!(icon(a).key, icon(b).key);
            assert_eq!(icon(b).local, Rect::new(354., 19., 22., 22.));
            assert_eq!(icon(b).rect, Rect::new(772., 41., 22., 22.));
            assert_eq!(icon(b).hit, icon(b).rect);
            assert_eq!(icon(b).visual.width, 34.);
        }
    }
    #[test]
    fn shares_respect_caps_minima_and_overflow() {
        let items = [
            Item::new(0).height(Length::fixed(20.)),
            Item::new(1).height(Length::FILL.limits(10., 20.)),
            Item::new(2).height(Length::flex(2.).limits(15., 60.)),
            Item::new(3),
        ];
        let column = |h| {
            Layout::column()
                .gap(2.)
                .place(Placed::root(Rect::new(0., 0., 12., h)), items)
        };
        assert_eq!(column(136.).map(|p| p.rect.height), [20., 20., 60., 30.]);
        assert_eq!(column(31.).map(|p| p.rect.y), [0., 22., 34., 51.]);
        assert_eq!(column(31.)[3].hit.height, 0.);
    }
    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "duplicate sibling")]
    fn rejects_duplicates() {
        Layout::row().place(Placed::root(Rect::new(0., 0., 2., 2.)), [Item::new(3); 2]);
    }
}

use super::Collection;
use std::{collections::HashMap, hash::Hash};

/// Optional transient state for the current viewport, overscan and one pressed
/// key. A slot never migrates to another item. Keep persistent values in the
/// host model, as items that leave the working set are discarded on sync.
///
/// Call [Self::sync] after layout, input or motion changes the visible range.
/// It only visits that range and the previous working set, not the catalogue.
pub struct Cells<K, T> {
    entries: HashMap<K, (bool, T)>,
    mark: bool,
}

impl<K, T> Default for Cells<K, T> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            mark: false,
        }
    }
}

impl<K: Copy + Eq + Hash, T> Cells<K, T> {
    pub fn sync(&mut self, list: &Collection<K>, mut make: impl FnMut(K) -> T) {
        self.mark = !self.mark;
        let mark = self.mark;
        for key in list.visible().map(|(key, _)| key).chain(list.pressed()) {
            self.entries
                .entry(key)
                .or_insert_with(|| (mark, make(key)))
                .0 = mark;
        }
        self.entries.retain(|_, entry| entry.0 == mark);
    }

    pub fn get(&self, key: K) -> Option<&T> {
        self.entries.get(&key).map(|p| &p.1)
    }
    pub fn get_mut(&mut self, key: K) -> Option<&mut T> {
        self.entries.get_mut(&key).map(|p| &mut p.1)
    }
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (K, &mut T)> {
        self.entries.iter_mut().map(|(&k, v)| (k, &mut v.1))
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Draw in model order using the current canvas coordinate system. Call
    /// after sync. Offscreen cells can keep motion without submitting ink.
    #[cfg(feature = "drawing")]
    pub fn paint(
        &self,
        list: &Collection<K>,
        canvas: &mut crate::view::Canvas,
        mut draw: impl FnMut(&mut crate::view::Canvas, K, crate::optics::Rect, &T),
    ) -> usize {
        let v = list.viewport();
        let mut count = 0;
        canvas.clipped(v, |c| {
            for (key, r) in list.visible() {
                if r.x + r.width <= v.x
                    || r.x >= v.x + v.width
                    || r.y + r.height <= v.y
                    || r.y >= v.y + v.height
                {
                    continue;
                }
                if let Some(state) = self.get(key) {
                    draw(c, key, r, state);
                    count += 1;
                }
            }
        });
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        collection::Layout,
        optics::{Rect, Vec2},
    };
    #[test]
    fn retain_the_pointer_owner_without_transferring_its_state() {
        let mut list = Collection::default();
        list.set_layout(Rect::new(0., 0., 300., 120.), Layout::list(32., 4.));
        list.set_items(0..1000);
        list.set_reduced_motion(true);
        let mut cells = Cells::default();
        cells.sync(&list, |_| 0);
        *cells.get_mut(0).unwrap() = 19;
        list.press(Vec2::new(10., 10.));
        list.drag(Vec2::new(10., -800.));
        cells.sync(&list, |_| 0);
        assert!(list.offset() > 120.);
        assert_eq!(cells.get(0), Some(&19));
        assert!(cells.len() <= 8);
        for (k, v) in cells.iter_mut() {
            if k != 0 {
                assert_eq!(*v, 0);
            }
        }
        list.cancel();
        cells.sync(&list, |_| 0);
        assert_eq!(cells.get(0), None);
        list.set_items([]);
        cells.sync(&list, |_| 0);
        assert!(cells.is_empty());
    }
    #[test]
    fn reordering_reuses_by_identity() {
        let mut list = Collection::default();
        list.set_layout(Rect::new(0., 0., 240., 140.), Layout::grid(3, 60., 6.));
        list.set_items([2, 4, 6, 8]);
        let mut cells = Cells::default();
        cells.sync(&list, |key| key);
        list.set_items([8, 2, 6]);
        cells.sync(&list, |_| panic!("recreated"));
        assert_eq!(cells.get(8), Some(&8));
        assert_eq!(cells.get(4), None);
    }
}

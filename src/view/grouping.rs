use super::Group;
use crate::optics::{Glass, Material, Rect, Shape, Vec2};

/// How a set of local boxes generates glass in [`Group::glass_group`].
/// Grouping affects only the optical surface. Each child keeps its own
/// layout, identity, interaction state and animation.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum GlassGrouping {
    /// One lens and shadow per child, all sampling the same backdrop.
    #[default]
    Independent,
    /// One continuous distance field with a single material and shadow.
    /// `distance` controls the smooth union in logical points. The renderer
    /// limits the join by the smallest half-extent. Distant contours stay separate.
    Fused { distance: f32 },
    /// One lens around the bounds of all visible children. `padding` adds
    /// logical points on each side. No individual child lenses are emitted.
    Shared { padding: f32 },
}

impl Group<'_> {
    /// Paint only the glass for a row or cluster, without adding a pass
    /// between peers. Draw base ink before this call and foreground ink
    /// afterwards. Use [`Self::overlay`] for a second optical depth.
    ///
    /// Supply boxes **local to this group**, for example
    /// `children.iter().map(|p| p.local)` for a layout in the same space.
    /// The group translates them exactly once. Animated rectangles work too.
    /// Collapsed children contribute no geometry, padding or shadow.
    ///
    /// Each fused call creates its own container in the current pass. Use
    /// separate calls for unrelated clusters to bound per-pixel shader work.
    pub fn glass_group(
        &mut self,
        mode: GlassGrouping,
        material: Material,
        shape: Shape,
        z: i32,
        children: impl IntoIterator<Item = Rect>,
    ) {
        let lens = |r| Glass::new(r).shape(shape).material(material).z(z);
        match mode {
            GlassGrouping::Independent => {
                for r in children {
                    self.glass(lens(r));
                }
            }
            GlassGrouping::Fused { distance } => {
                self.fuse(distance.max(0.), z, children.into_iter().map(lens));
            }
            GlassGrouping::Shared { padding } => {
                let bounds = children
                    .into_iter()
                    .filter(|r| r.width > 0. && r.height > 0. && r.center().is_finite())
                    .map(|r| {
                        let start = Vec2::new(r.x, r.y);
                        (start, start + Vec2::new(r.width, r.height))
                    })
                    .reduce(|(lo, hi), (a, b)| (lo.min(a), hi.max(b)));
                if let Some((lo, hi)) = bounds {
                    let pad = if padding.is_finite() {
                        padding.max(0.)
                    } else {
                        0.
                    };
                    let size = hi - lo + 2. * pad;
                    self.glass(lens(Rect::new(lo.x - pad, lo.y - pad, size.x, size.y)));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::Composition;
    use GlassGrouping::*;

    const FIRST: Rect = Rect::new(4., 8., 30., 18.);
    const SECOND: Rect = Rect::new(36., 10., 28., 14.);
    const HIDDEN: Rect = Rect::new(-900., 2., 0., 20.);

    #[test]
    fn switching_modes_replaces_sheets_and_translates_nested_boxes_once() {
        let mut frame = Composition::new((640, 480), 2.);
        let mut material = Material::clear();
        material.shadow.opacity = 0.41;
        for (mode, sheets, parts) in [
            (Independent, 2, 1),
            (Fused { distance: 6. }, 1, 2),
            (Shared { padding: 4. }, 1, 1),
            (Independent, 2, 1),
        ] {
            frame.reset((640, 480), 2.);
            frame.root().group(Vec2::new(11., 7.), |group| {
                group.surface(Glass::new(Rect::new(20., 30., 100., 80.)), |panel| {
                    panel.glass_group(
                        mode,
                        material,
                        Shape::Rounded(6.),
                        3,
                        [HIDDEN, FIRST, SECOND],
                    );
                });
            });
            assert_eq!(frame.pass_count(), 2);
            let layers = frame.drawing().accents.layers();
            assert_eq!(layers.len(), sheets);
            let layer = layers[0];
            assert_eq!((layer.z, layer.parts.len()), (3, parts));
            let first = layer.parts[0];
            assert_eq!(first.material.shadow.opacity, 0.41);
            assert_eq!(first.shape, Shape::Rounded(6.));
            let expected = match mode {
                Shared { .. } => Rect::new(31., 41., 68., 26.),
                _ => Rect::new(35., 45., 30., 18.),
            };
            assert_eq!(first.rect, expected);
        }
    }

    #[test]
    fn separate_clusters_keep_their_own_spacing_and_empty_groups_cost_no_passes() {
        let mut frame = Composition::new((400, 200), 1.);
        let mut ui = frame.root();
        for (z, distance) in [(7, 6.), (3, 4.)] {
            ui.glass_group(
                Fused { distance },
                Material::clear(),
                Shape::Capsule,
                z,
                [FIRST, SECOND],
            );
        }
        ui.overlay(|g| {
            for mode in [Independent, Shared { padding: 8. }, Fused { distance: 5. }] {
                g.glass_group(mode, Material::clear(), Shape::Capsule, 0, [HIDDEN]);
            }
        });
        ui.glass(Glass::new(FIRST).z(9));
        assert_eq!(frame.pass_count(), 1);
        let layers = frame.drawing().scene.layers();
        assert_eq!(layers.len(), 3);
        assert_eq!((layers[0].spacing, layers[1].spacing), (4., 6.));
        assert_eq!((layers[0].parts.len(), layers[1].parts.len()), (2, 2));
    }

    #[test]
    fn independent_peers_share_the_second_pass_above_a_panel() {
        for count in [10, 100, 500] {
            let mut frame = Composition::new((1200, 800), 1.);
            let panel = Glass::new(Rect::new(0., 0., 1200., 800.));
            frame.root().surface(panel, |g| {
                let peers = (0..count)
                    .map(|i| Rect::new((i % 25) as f32 * 48., (i / 25) as f32 * 40., 40., 32.));
                g.glass_group(Independent, Material::clear(), Shape::Capsule, 0, peers);
            });
            assert_eq!(frame.pass_count(), 2);
            assert_eq!(frame.drawing().accents.layers().len(), count);
        }
    }
}

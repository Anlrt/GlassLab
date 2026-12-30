use crate::{
    optics::{Glass, Rect, Shape},
    view::{Canvas, Group, Ink},
};

/// A control in one local coordinate space. Background ink (e.g. a
/// track), an optional optical surface and sharp foreground content
/// are separate so a whole row can share one refraction pass.
pub trait Paint {
    fn paint_base(&self, _canvas: &mut Canvas, _bounds: Rect) {}
    fn lens(&self, _bounds: Rect) -> Option<Glass> {
        None
    }
    fn paint_front(&self, _canvas: &mut Canvas, _bounds: Rect) {}
    fn focused(&self) -> bool {
        false
    }

    /// Stable outline for keyboard and controller focus, before halo padding.
    fn focus_geometry(&self, bounds: Rect) -> (Rect, Shape) {
        (bounds, Shape::Capsule)
    }

    /// Draw one control. For independent siblings prefer [paint_controls].
    fn draw(&self, group: &mut Group<'_>, bounds: Rect)
    where
        Self: Sized,
    {
        paint_controls(group, &[(self, bounds)]);
    }
}

/// Draw non-overlapping controls in three sweeps. The slice may live on
/// the stack. Peers share textures and optical passes. The frame owns the
/// resulting geometry and ink. For overlapping controls call this once per
/// optical depth.
pub fn paint_controls(group: &mut Group<'_>, controls: &[(&dyn Paint, Rect)]) {
    paint_batch(group, controls.iter().copied());
}

pub(crate) fn paint_batch<'a>(
    group: &mut Group<'_>,
    controls: impl Iterator<Item = (&'a dyn Paint, Rect)> + Clone,
) {
    let visible = || {
        controls
            .clone()
            .filter(|(_, r)| r.width > 0. && r.height > 0. && r.center().is_finite())
    };
    group.content(|c| {
        for (control, rect) in visible() {
            control.paint_base(c, rect);
        }
    });
    for (control, rect) in visible() {
        if let Some(lens) = control.lens(rect) {
            group.glass(lens);
        }
    }
    group.content(|c| {
        for (control, rect) in visible() {
            control.paint_front(c, rect);
            if control.focused() {
                let (rect, shape) = control.focus_geometry(rect);
                let halo = Rect::new(
                    rect.x - 5.,
                    rect.y - 5.,
                    rect.width + 10.,
                    rect.height + 10.,
                );
                let outer = match shape {
                    Shape::Rounded(radius) => Shape::Rounded(radius.max(0.) + 5.),
                    Shape::Continuous(radius) => Shape::Continuous(radius.max(0.) + 5.),
                    Shape::Capsule | Shape::Superellipse(_) => shape,
                };
                if c.appearance().increase_contrast {
                    // Opposing bands keep the indicator distinct over
                    // both bright artwork and deep shadows.
                    c.outline_shape(halo, outer, 5., Ink(0x030917, 1.));
                    c.outline_shape(halo, outer, 3., Ink(0x9efff1, 1.));
                } else {
                    c.outline_shape(halo, outer, 2., Ink(0x9efff1, 0.94));
                }
            }
        }
    });
}

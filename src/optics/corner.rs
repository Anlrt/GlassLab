//! Derive a nested corner from a guide rather than estimating its extent.
use super::{Glass, Shape, Vec2};

/// Target corner style for [Glass::inset] or [Glass::outset].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    /// Circular arcs.
    Rounded,
    /// Fourth-order corners tangent to the sides.
    Continuous,
}

// Relative diagonal setback of a fourth-order corner vs a circular arc.
// (1 - 2^(-1/4)) / (1 - 2^(-1/2)) = 1 / (1 + 2^(-1/4)).
const CONTINUOUS_SCALE: f32 = 1. / (1. + 0.840_896_4);

impl Glass {
    /// Expand the layout box on all sides and derive the corner extent.
    /// The new contour matches the requested gap at the straight sides and
    /// diagonal support lines when both corners fit. Intermediate distances
    /// are approximate. A single superellipse cannot represent an exact
    /// constant-distance offset of a circle. The shorter side limits the fit.
    ///
    /// Spacing is in logical points before deformation. Negative or nonfinite
    /// spacing means zero. Style conversion still applies at zero spacing.
    ///
    /// ```
    /// use glass_lab::optics::{Corner, Glass, Rect, Shape};
    /// let guide = Glass::new(Rect::new(20., 20., 600., 360.))
    ///     .shape(Shape::Rounded(72.));
    /// let panel = guide.outset(20., Corner::Continuous);
    /// assert_eq!(panel.rect, Rect::new(0., 0., 640., 400.));
    /// ```
    pub fn outset(self, spacing: f32, style: Corner) -> Self {
        self.offset_corner(nonnegative(spacing), style)
    }

    /// Shrink the layout box, preserving its centre. Each dimension stops at
    /// zero. Matches the same support lines as [Glass::outset] until clamped.
    pub fn inset(self, spacing: f32, style: Corner) -> Self {
        self.offset_corner(-nonnegative(spacing), style)
    }

    fn offset_corner(mut self, delta: f32, style: Corner) -> Self {
        let half = 0.5 * Vec2::new(self.rect.width, self.rect.height).max(Vec2::ZERO);
        let contour = self.shape.contour(half);
        let axes = contour.axes;
        let equivalent = match self.shape {
            Shape::Rounded(_) | Shape::Capsule => axes.x,
            Shape::Continuous(_) => axes.x * CONTINUOUS_SCALE,
            Shape::Superellipse(_) => {
                // Support of an anisotropic L^p ball in direction (1,1).
                let setback = axes.element_sum() - contour.span(Vec2::ONE, axes);
                setback / (2. - std::f32::consts::SQRT_2)
            }
        };
        let expanded = (half + delta).max(Vec2::ZERO);
        self.rect = super::Rect::centered(self.rect.center(), expanded * 2.);
        let limit = expanded.min_element();
        let radius = (equivalent + delta).max(0.);
        self.shape = match style {
            Corner::Rounded => Shape::Rounded(radius.min(limit)),
            Corner::Continuous => Shape::Continuous((radius / CONTINUOUS_SCALE).min(limit)),
        };
        self
    }
}

fn nonnegative(spacing: f32) -> f32 {
    if spacing.is_finite() {
        spacing.max(0.)
    } else {
        0.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::optics::Rect;

    #[test]
    fn mirrored_guides_keep_the_same_gap_and_hit_boundary() {
        let guide = Glass::new(Rect::new(20., 20., 640., 640.)).shape(Shape::Rounded(140.));
        let panel = guide.outset(20., Corner::Continuous);
        assert_eq!(panel.rect, Rect::new(0., 0., 680., 680.));
        for corner in [Vec2::splat(160.), Vec2::splat(520.)] {
            let sign = (corner - panel.rect.center()).signum();
            let normal = sign.normalize();
            assert!(panel.contains(corner + normal * 159.98));
            assert!(!panel.contains(corner + normal * 160.02));
        }
        let inner = panel.inset(20., Corner::Rounded);
        assert_eq!(inner.rect, guide.rect);
        assert!(matches!(inner.shape,Shape::Rounded(r) if (r-140.).abs()<1e-4));
    }

    #[test]
    fn tight_layout_clamps_and_collapses_about_the_centre() {
        let glass = Glass::new(Rect::new(0., 0., 90., 40.));
        assert_eq!(
            glass.outset(10., Corner::Continuous).shape,
            Shape::Continuous(30.)
        );
        let tiny = glass.inset(30., Corner::Rounded);
        assert_eq!(tiny.rect, Rect::new(30., 20., 30., 0.));
        assert_eq!(tiny.shape, Shape::Rounded(0.));
        for gap in [f32::NAN, f32::INFINITY, -1.] {
            assert_eq!(glass.outset(gap, Corner::Rounded).rect, glass.rect);
        }
    }

    #[test]
    fn rectangular_superellipse_uses_both_axes() {
        let glass = Glass::new(Rect::new(0., 0., 240., 160.)).shape(Shape::Superellipse(3.));
        let grown = glass.outset(4., Corner::Rounded);
        let diagonal = Vec2::ONE.normalize();
        let support = |g: Glass| {
            let half = Vec2::new(g.rect.width, g.rect.height) * 0.5;
            g.shape.contour(half).span(diagonal, half)
        };
        assert!((support(grown) - support(glass) - 4.).abs() < 0.001);
    }
}

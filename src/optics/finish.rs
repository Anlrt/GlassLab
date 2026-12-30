//! Optical treatments are independent of shape and interaction state.
use super::{Color, Material, Shadow};

/// Depth (ray displacement scale) and width (falloff distance) in logical points.
/// The inner band bends into the surface, the outer band samples beyond its edge.
/// A zero inner width follows the curvature. A zero outer width disables that band.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Refraction {
    pub depth: f32,
    pub width: f32,
}

impl Refraction {
    pub const fn new(depth: f32, width: f32) -> Self {
        Self { depth, width }
    }
}

/// Projected and Enhanced controls. Stored per sheet, including a fused group.
/// Values are clamped for rendering. Classic retains its original response.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Finish {
    /// Inner distance in points. Zero uses the original curvature-dependent profile.
    pub inner_width: f32,
    /// Blend from curvature-derived width to the explicit inner width.
    /// Resolved on the actual surface, including during a morph.
    pub width_weight: f32,
    pub outer: Refraction,
    /// Fraction of interior blur retained at the silhouette, from 0 to 1.
    pub edge_frost: f32,
    /// Distance in points over which blur returns to full strength.
    pub transition: f32,
    /// Local colour transfer from just outside the contour, from 0 to 1.
    pub bleed: f32,
    /// Compress bright backgrounds for light foregrounds (0 to 1).
    /// Negative values lift dark backgrounds for dark ink instead.
    pub adaptation: f32,
    /// Independent intensities for the two opposed highlights, from 0 to 2.
    pub key: f32,
    pub fill: f32,
}

impl Finish {
    pub const NEUTRAL: Self = Self {
        inner_width: 0.,
        width_weight: 1.,
        outer: Refraction::new(0., 0.),
        edge_frost: 1.,
        transition: 0.,
        bleed: 0.,
        adaptation: 0.,
        key: 1.,
        fill: 1.,
    };
}

impl Default for Finish {
    fn default() -> Self {
        Self::NEUTRAL
    }
}

impl Material {
    /// Controls on artwork. The rim stays sharp while the interior attenuates
    /// bright detail behind light ink.
    pub const fn regular() -> Self {
        Self {
            depth: 26.,
            frost: 6.,
            refraction: 0.81,
            dispersion: 0.37,
            dim: 0.065,
            specular: 0.52,
            finish: Finish {
                outer: Refraction::new(6., 3.8),
                transition: 15.,
                edge_frost: 0.04,
                bleed: 0.115,
                adaptation: 0.9,
                fill: 0.73,
                ..Finish::NEUTRAL
            },
            ..Self::clear()
        }
    }

    /// Larger surfaces with several lines of light text or controls.
    pub const fn panel() -> Self {
        let regular = Self::regular();
        Self {
            depth: 35.,
            frost: 19.,
            dim: 0.105,
            specular: 0.49,
            finish: Finish {
                transition: 24.,
                outer: Refraction::new(9., 5.),
                adaptation: 0.98,
                bleed: 0.13,
                ..regular.finish
            },
            ..regular
        }
    }

    /// Mobile transparent thumb or pressed control. No tint or wide blur.
    pub const fn lens() -> Self {
        Self {
            depth: 25.,
            refraction: 0.86,
            dispersion: 0.42,
            specular: 0.61,
            finish: Finish {
                outer: Refraction::new(4.5, 3.2),
                transition: 10.,
                bleed: 0.075,
                fill: 0.82,
                ..Finish::NEUTRAL
            },
            shadow: Shadow {
                offset_y: 4.,
                blur: 9.,
                opacity: 0.2,
            },
            ..Self::clear()
        }
    }

    /// Emphasise a single action. Alpha controls how much artwork remains.
    pub const fn tinted(mut self, color: Color) -> Self {
        self.tint = Some(color);
        self
    }

    /// Select separate inward and outward profiles. The inner depth is the
    /// existing material depth, so previous depth editors remain effective.
    pub const fn refractions(mut self, inner: Refraction, outer: Refraction) -> Self {
        self.depth = inner.depth;
        self.finish.inner_width = inner.width;
        self.finish.width_weight = 1.;
        self.finish.outer = outer;
        self
    }

    /// Interpolate two materials for reversible control feedback. Tint uses
    /// alpha-weighted channels so fading a colour to clear never fades to black.
    pub fn mix(self, other: Self, t: f32) -> Self {
        if t <= 0. || !t.is_finite() {
            return self;
        }
        if t >= 1. {
            return other;
        }
        let lerp = |a: f32, b: f32| a + (b - a) * t;
        let tint = match (self.tint, other.tint) {
            (None, None) => None,
            (Some(c), None) => Some(c.with_alpha(c.alpha * (1. - t))),
            (None, Some(c)) => Some(c.with_alpha(c.alpha * t)),
            (Some(a), Some(b)) => {
                let alpha = lerp(a.alpha, b.alpha);
                let u = (t * b.alpha / alpha.max(f32::EPSILON)).clamp(0., 1.);
                let channel = |shift: u32| {
                    let x = ((a.rgb >> shift) & 255) as f32;
                    let y = ((b.rgb >> shift) & 255) as f32;
                    ((x + (y - x) * u).round() as u32) << shift
                };
                Some(Color::hex(channel(16) | channel(8) | channel(0)).with_alpha(alpha))
            }
        };
        let (a, b) = (self.finish, other.finish);
        let weight = |m: Finish| {
            if m.inner_width > 0. {
                m.width_weight.clamp(0., 1.)
            } else {
                0.
            }
        };
        let (wa, wb) = ((1. - t) * weight(a), t * weight(b));
        let (inner_width, width_weight) = if wa + wb > 0. {
            (
                (wa * a.inner_width + wb * b.inner_width) / (wa + wb),
                wa + wb,
            )
        } else {
            (0., 1.)
        };
        Self {
            depth: lerp(self.depth, other.depth),
            refraction: lerp(self.refraction, other.refraction),
            frost: lerp(self.frost, other.frost),
            dispersion: lerp(self.dispersion, other.dispersion),
            specular: lerp(self.specular, other.specular),
            dim: lerp(self.dim, other.dim),
            tint,
            shadow: Shadow {
                offset_y: lerp(self.shadow.offset_y, other.shadow.offset_y),
                blur: lerp(self.shadow.blur, other.shadow.blur),
                opacity: lerp(self.shadow.opacity, other.shadow.opacity),
            },
            finish: Finish {
                inner_width,
                width_weight,
                outer: Refraction::new(
                    lerp(a.outer.depth, b.outer.depth),
                    lerp(a.outer.width, b.outer.width),
                ),
                edge_frost: lerp(a.edge_frost, b.edge_frost),
                transition: lerp(a.transition, b.transition),
                bleed: lerp(a.bleed, b.bleed),
                adaptation: lerp(a.adaptation, b.adaptation),
                key: lerp(a.key, b.key),
                fill: lerp(a.fill, b.fill),
            },
        }
    }
}

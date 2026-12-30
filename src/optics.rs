//! Frame-local glass geometry. Units are logical points, positive Y points down.
//! Each container describes one continuous surface, with one material and one shadow.
pub use crate::motion::{Animated, Spring};
pub use glam::Vec2;

mod corner;
mod finish;
pub use corner::Corner;
pub use finish::{Finish, Refraction};

/// Host-selected visual preferences. These are independent of motion, layout
/// and the platform. Set them before painting the frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Appearance {
    /// Use opaque supporting surfaces and solid handles. A marker over
    /// existing text becomes a contour so the label remains readable.
    pub reduce_transparency: bool,
    /// Keep a stronger boundary and protect foreground contrast over art.
    pub increase_contrast: bool,
}

/// What a glass part supports when accessibility preferences are active.
/// For a fused sheet the first visible part also chooses the role.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlassRole {
    /// Light ink over dark glass. Negative [Finish::adaptation] reverses this.
    #[default]
    Surface,
    /// Always support dark ink, even when animating to a neutral clear lens.
    LightSurface,
    /// A moving handle that must remain distinct from the rail beneath it.
    Handle,
    /// A selection or focus lens over already painted text or icons.
    Overlay,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}
impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
    pub fn center(self) -> Vec2 {
        Vec2::new(self.x + self.width * 0.5, self.y + self.height * 0.5)
    }
    pub fn centered(center: Vec2, size: Vec2) -> Self {
        let start = center - 0.5 * size;
        Self::new(start.x, start.y, size.x, size.y)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Capsule,
    Rounded(f32),
    /// Straight sides joined by fourth-order corners. The radius is the
    /// extent of each corner along the edges, clamped to half the short side.
    Continuous(f32),
    /// A Lamé curve fitted to both dimensions. The exponent is clamped to
    /// 2..=8. Two gives an ellipse. Four (also the nonfinite fallback)
    /// gives a squircle in square bounds.
    Superellipse(f32),
}

// A central rectangle swept by an axis-aligned Lᵖ ball. A single descriptor
// keeps pointer tests, the shear support and both GPU pipelines in sync.
#[derive(Clone, Copy)]
pub(crate) struct Contour {
    axes: Vec2,
    exponent: f32,
}

impl Shape {
    pub(crate) fn contour(self, half: Vec2) -> Contour {
        let short = half.min_element().max(0.);
        let radius = |v: f32| Vec2::splat(v.max(0.).min(short));
        let (axes, exponent) = match self {
            Self::Capsule => (Vec2::splat(short), 2.),
            Self::Rounded(r) => (radius(r), 2.),
            Self::Continuous(r) => (radius(r), 4.),
            Self::Superellipse(n) => (half, if n.is_finite() { n.clamp(2., 8.) } else { 4. }),
        };
        Contour { axes, exponent }
    }
}

impl Contour {
    fn circular(self) -> bool {
        self.axes.min_element() <= 0. || (self.exponent == 2. && self.axes.x == self.axes.y)
    }

    fn contains(self, local: Vec2, half: Vec2) -> bool {
        let q = (local.abs() - half + self.axes).max(Vec2::ZERO);
        if self.circular() {
            return q.length_squared() <= self.axes.x * self.axes.x;
        }
        let u = q / self.axes;
        u.x.powf(self.exponent) + u.y.powf(self.exponent) <= 1.
    }

    fn span(self, direction: Vec2, half: Vec2) -> f32 {
        // The support of a p-ball is its dual norm with q = p/(p-1).
        // Keep the shear coordinate in [-1, 1] even on wider diagonals.
        let radius = if self.circular() {
            self.axes.x
        } else {
            let q = self.exponent / (self.exponent - 1.);
            let u = direction.abs() * self.axes;
            (u.x.powf(q) + u.y.powf(q)).powf(q.recip())
        };
        radius + direction.abs().dot(half - self.axes)
    }

    #[cfg(feature = "drawing")]
    pub(crate) fn gpu(self, scale: f32) -> (f32, [f32; 4]) {
        let radius = self.axes.min_element() * scale;
        let curve = if self.circular() || radius < 0.0001 {
            [0.; 4]
        } else {
            let inv = (self.axes * scale).recip();
            [inv.x, inv.y, self.exponent, self.exponent.recip()]
        };
        (radius, curve)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Color {
    pub rgb: u32,
    pub alpha: f32,
}
impl Color {
    pub const fn hex(rgb: u32) -> Self {
        Self { rgb, alpha: 1. }
    }
    pub fn with_alpha(self, alpha: f32) -> Self {
        Self {
            alpha: alpha.clamp(0., 1.),
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Shadow {
    pub offset_y: f32,
    pub blur: f32,
    pub opacity: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Material {
    pub depth: f32,
    pub refraction: f32,
    pub frost: f32,
    pub dispersion: f32,
    pub specular: f32,
    pub dim: f32,
    pub tint: Option<Color>,
    pub shadow: Shadow,
    /// Projected and Enhanced response. Neutral by default for existing clear lenses.
    pub finish: Finish,
}
impl Material {
    pub const fn clear() -> Self {
        Self {
            depth: 32.,
            refraction: 0.75,
            frost: 0.,
            dispersion: 0.18,
            specular: 0.65,
            dim: 0.,
            tint: None,
            finish: Finish::NEUTRAL,
            shadow: Shadow {
                offset_y: 10.,
                blur: 19.,
                opacity: 0.18,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContainerId(usize);

#[derive(Clone, Copy, Debug)]
pub struct Glass {
    pub rect: Rect,
    pub shape: Shape,
    pub material: Material,
    pub role: GlassRole,
    overlay_strength: f32,
    strain: Vec2,
    flow: Vec2,
    group: Option<ContainerId>,
    z: i32,
}
impl Glass {
    // Container IDs belong to one Scene. Composition assigns fresh IDs
    // in the destination pass, even when reusing an existing glass value.
    #[cfg(feature = "drawing")]
    pub(crate) fn placed(mut self, origin: Vec2) -> Self {
        self.rect.x += origin.x;
        self.rect.y += origin.y;
        self.group = None;
        self
    }

    pub fn new(rect: Rect) -> Self {
        Self {
            rect,
            shape: Shape::Capsule,
            material: Material::clear(),
            role: GlassRole::Surface,
            overlay_strength: 1.,
            strain: Vec2::ZERO,
            flow: Vec2::ZERO,
            group: None,
            z: 0,
        }
    }
    pub fn shape(mut self, shape: Shape) -> Self {
        self.shape = shape;
        self
    }
    pub fn material(mut self, material: Material) -> Self {
        self.material = material;
        self
    }
    /// Set how the sheet responds to [Appearance]. Geometry is unaffected.
    pub fn role(mut self, role: GlassRole) -> Self {
        self.role = role;
        self.overlay_strength = 1.;
        self
    }

    /// Mark a transient overlay and fade its accessibility outline in step
    /// with the host's own material animation. A plain [GlassRole::Overlay]
    /// uses full strength.
    pub fn overlay(mut self, strength: f32) -> Self {
        self.role = GlassRole::Overlay;
        self.overlay_strength = if strength.is_finite() {
            strength.clamp(0., 1.)
        } else {
            0.
        };
        self
    }

    /// None for supporting surfaces and handles.
    pub fn overlay_strength(&self) -> Option<f32> {
        (self.role == GlassRole::Overlay).then_some(self.overlay_strength)
    }
    /// Area-preserving stretch along an arbitrary axis. Encode angle θ as
    /// (cos(2θ), sin(2θ)) times log(stretch), continuous when motion reverses.
    pub fn deform(mut self, strain: Vec2) -> Self {
        self.strain = if strain.is_finite() {
            strain.clamp_length_max(0.30)
        } else {
            Vec2::ZERO
        };
        self
    }
    pub fn strain(&self) -> Vec2 {
        self.strain
    }
    /// Round the leading edge and taper the trailing edge along a signed
    /// direction. Magnitude is a fraction of the transverse radius (max 0.22).
    /// The area-preserving shear is applied before the stretch from `deform`.
    pub fn flow(mut self, flow: Vec2) -> Self {
        self.flow = if flow.is_finite() {
            flow.clamp_length_max(0.22)
        } else {
            Vec2::ZERO
        };
        self
    }
    // Slide each chord along the direction of travel by A * (t² - 1/4).
    // The transverse coordinate t is unchanged, so the inverse is exact.
    // A disk has mean t² = 1/4, keeping its centroid at the pointer.
    pub(crate) fn flow_map(&self) -> (Vec2, Vec2) {
        if self.flow == Vec2::ZERO {
            return (Vec2::ZERO, Vec2::ZERO);
        }
        let across = self.flow.perp().normalize_or_zero();
        let half = Vec2::new(self.rect.width, self.rect.height) * 0.5;
        let span = self.shape.contour(half).span(across, half).max(0.001);
        (self.flow * span, across / span)
    }
    // Exponential of a traceless symmetric 2x2 matrix. The inverse uses the
    // same diagonals swapped and the opposite off-diagonal (determinant 1).
    pub(crate) fn stretch_matrix(&self) -> [f32; 3] {
        let s = self.strain.length();
        if s < 1e-6 {
            return [1., 0., 1.];
        }
        let k = self.strain * (s.sinh() / s);
        let mean = s.cosh();
        [mean + k.x, k.y, mean - k.x]
    }
    /// Move an attachment point with the rendered shape. Both offsets are
    /// relative to the shape's center. Inverse of [Self::local_offset].
    pub fn world_offset(&self, local: Vec2) -> Vec2 {
        let (shift, across) = self.flow_map();
        let t = across.dot(local);
        let q = local + shift * (t * t - 0.25);
        let [a, b, d] = self.stretch_matrix();
        Vec2::new(a * q.x + b * q.y, b * q.x + d * q.y)
    }

    /// Convert a displacement from the shape's center back to its rest frame.
    pub fn local_offset(&self, delta: Vec2) -> Vec2 {
        let [a, b, d] = self.stretch_matrix();
        let unscaled = Vec2::new(d * delta.x - b * delta.y, a * delta.y - b * delta.x);
        let (shift, across) = self.flow_map();
        let t = across.dot(unscaled);
        unscaled - shift * (t * t - 0.25)
    }
    /// Hit test the same deformed contour used by the renderer.
    pub fn contains(&self, point: Vec2) -> bool {
        let half = Vec2::new(self.rect.width, self.rect.height) * 0.5;
        if half.min_element() <= 0. || !half.is_finite() || !point.is_finite() {
            return false;
        }
        let local = self.local_offset(point - self.rect.center());
        local.is_finite() && self.shape.contour(half).contains(local, half)
    }
    pub fn container(mut self, id: ContainerId) -> Self {
        self.group = Some(id);
        self
    }
    pub fn z(mut self, z: i32) -> Self {
        self.z = z;
        self
    }
}

#[derive(Debug)]
pub struct Layer {
    pub z: i32,
    pub spacing: f32,
    pub parts: Vec<Glass>,
}

#[derive(Debug)]
pub struct Scene {
    pub light_degrees: f32,
    reflection_shift: Vec2,
    appearance: Appearance,
    layers: Vec<Layer>,
    // Keep the part vectors of last frame's peers for the next build.
    // Only the active prefix is valid for this frame.
    active: usize,
}
impl Default for Scene {
    fn default() -> Self {
        Self {
            light_degrees: -34.,
            reflection_shift: Vec2::ZERO,
            appearance: Appearance::default(),
            layers: Vec::new(),
            active: 0,
        }
    }
}
impl Scene {
    pub fn new() -> Self {
        Self::default()
    }

    /// Preferences for low-level glass drawing. Higher-level hosts should
    /// set them on the entire drawing so ink receives them as well.
    pub fn set_appearance(&mut self, appearance: Appearance) {
        self.appearance = appearance;
    }

    pub fn appearance(&self) -> Appearance {
        self.appearance
    }

    pub fn set_light_angle(&mut self, degrees: f32) {
        if degrees.is_finite() {
            self.light_degrees = degrees % 360.;
        }
    }

    /// Scale the two components of the rim tangent `(-normal.y, normal.x)`
    /// to shift Projected reflections in units of the local outer ray reach.
    /// Positive X shifts the top edge right and the bottom edge left.
    /// Positive Y shifts the right edge down and the left edge up.
    /// Components are clamped to `[-1, 1]`. Non-finite vectors are ignored.
    pub fn set_reflection_shift(&mut self, shift: Vec2) {
        if shift.is_finite() {
            self.reflection_shift = shift.clamp(-Vec2::ONE, Vec2::ONE);
        }
    }

    /// The current reflection offset coefficient. Defaults to zero.
    pub fn reflection_shift(&self) -> Vec2 {
        self.reflection_shift
    }

    /// The first visible part supplies the material. The container owns the Z order.
    /// Only use this ID with the scene that issued it.
    pub fn add_container(&mut self, spacing: f32, z: i32) -> ContainerId {
        let id = ContainerId(self.active);
        self.active += 1;
        let spacing = spacing.clamp(0., 512.);
        if let Some(layer) = self.layers.get_mut(id.0) {
            layer.z = z;
            layer.spacing = spacing;
            layer.parts.clear();
        } else {
            self.layers.push(Layer {
                z,
                spacing,
                parts: Vec::new(),
            });
        }
        id
    }

    #[cfg(feature = "drawing")]
    pub(crate) fn reset(&mut self) {
        // Release surplus part arrays after one smaller frame.
        self.layers.truncate(self.active);
        self.active = 0;
        self.light_degrees = Self::default().light_degrees;
        self.reflection_shift = Vec2::ZERO;
    }
    /// Collapsed geometry during transitions contributes neither glass nor a shadow.
    pub fn add(&mut self, glass: Glass) {
        let r = glass.rect;
        if r.width <= 0. || r.height <= 0. || !r.center().is_finite() {
            return;
        }
        if let Some(id) = glass.group {
            self.layers[..self.active][id.0].parts.push(glass);
        } else {
            let id = self.add_container(0., glass.z);
            let parts = &mut self.layers[id.0].parts;
            if parts.capacity() == 0 {
                parts.reserve_exact(1);
            }
            parts.push(glass);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.layers[..self.active]
            .iter()
            .all(|l| l.parts.is_empty())
    }
    /// Stable paint order, including for overlapping peers.
    pub fn layers(&self) -> Vec<&Layer> {
        let mut order: Vec<_> = self.layers[..self.active]
            .iter()
            .filter(|l| !l.parts.is_empty())
            .collect();
        order.sort_by_key(|layer| layer.z);
        order
    }

    // Most frames are built in paint order. Avoid allocating an index or
    // sorting it in that case, without changing the order of equal-Z peers.
    #[cfg(feature = "drawing")]
    pub(crate) fn paint_order(&self) -> impl Iterator<Item = &Layer> {
        let active = &self.layers[..self.active];
        let sorted = active.is_sorted_by_key(|layer| layer.z);
        let ordered = if sorted { Vec::new() } else { self.layers() };
        let direct = if sorted { active } else { &[] };
        direct.iter().filter(|l| !l.parts.is_empty()).chain(ordered)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accessibility_marker_follows_the_fade_of_a_transient_lens() {
        let part = Glass::new(Rect::new(1., 2., 100., 24.));
        assert_eq!(part.overlay_strength(), None);
        assert_eq!(part.overlay(0.35).overlay_strength(), Some(0.35));
        assert_eq!(part.overlay(f32::NAN).overlay_strength(), Some(0.));
        assert_eq!(part.overlay(1.2).overlay_strength(), Some(1.));
        assert_eq!(
            part.overlay(0.1)
                .role(GlassRole::Overlay)
                .overlay_strength(),
            Some(1.)
        );
    }

    #[test]
    fn diagonal_strain_is_reversible_and_preserves_area() {
        let unit = Glass::new(Rect::new(0., 0., 10., 10.));
        for axis in [0., 0.2, std::f32::consts::FRAC_PI_4, 1.1, 2.4, 3.24] {
            let v = Vec2::from_angle(axis);
            let g = unit.deform(Vec2::from_angle(axis * 2.) * 0.2);
            let [a, b, d] = g.stretch_matrix();
            assert!((a * d - b * b - 1.).abs() < 1e-6);
            assert!(g.local_offset(v * 0.2_f32.exp()).distance(v) < 1e-6);
            assert!(
                g.local_offset(v.perp() * (-0.2_f32).exp())
                    .distance(v.perp())
                    < 1e-6
            );
        }
        assert_eq!(unit.deform(Vec2::NAN).local_offset(Vec2::ONE), Vec2::ONE);
    }
    #[test]
    fn signed_flow_broadens_the_front_with_fixed_area_and_centroid() {
        let disk = Glass::new(Rect::new(-1., -1., 2., 2.));
        assert_eq!(disk.flow(Vec2::NAN).local_offset(Vec2::X), Vec2::X);
        for angle in [0., 0.3, 0.78, 2.5, std::f32::consts::PI, 4.7, 5.2] {
            let n = Vec2::from_angle(angle);
            let across = n.perp();
            let g = disk
                .flow(n * 0.18)
                .deform(Vec2::from_angle(2. * angle) * 0.09);
            // Same transverse chord, just outside the original leading
            // shoulder and just inside the original trailing shoulder.
            let point =
                |x: f32, y: f32| n * (x * 0.09_f32.exp()) + across * (y * (-0.09_f32).exp());
            assert!(g.contains(point(0.65, 0.8)));
            assert!(!g.contains(point(-0.56, 0.8)));
            let mut centroid = Vec2::ZERO;
            let mut area = 0.;
            for i in 0..256 {
                let t = (i as f32 + 0.5) / 128. - 1.;
                let half = (1. - t * t).sqrt();
                let shift = 0.18 * (t * t - 0.25);
                let start = point(shift - half, t);
                let end = point(shift + half, t);
                for p in [start, end] {
                    assert!((g.local_offset(p).length() - 1.).abs() < 1e-5);
                }
                let slice = start.distance(end) * (-0.09_f32).exp() / 128.;
                centroid += (start + end) * (slice * 0.5);
                area += slice;
            }
            assert!((area - std::f32::consts::PI).abs() < 0.001);
            assert!(centroid.length() < 0.0002);
        }
    }
    #[test]
    fn paint_order_and_collapsed_parts() {
        let mut s = Scene::new();
        let tile = Glass::new(Rect::new(1., 5., 30., 60.));
        let group = s.add_container(20., 2);
        s.add(tile.container(group));
        s.add(tile.z(1));
        s.add(Glass::new(Rect::new(5., 0., 0., 1.)).z(-1));
        s.add(tile.container(group));
        s.add(tile.z(2));
        let order = s.layers();
        assert_eq!(order.len(), 3);
        assert_eq!(order[0].z, 1);
        assert_eq!(order[1].parts.len(), 2);
        assert_eq!(order[2].parts.len(), 1);
        assert_eq!(order[1].parts[0].rect.center(), Vec2::new(16., 35.));
    }
}

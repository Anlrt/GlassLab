//! Frame-local glass geometry. Units are logical points, positive Y points down.
//! Each container describes one continuous surface, with one material and one shadow.
pub use crate::motion::{Animated, Spring};
pub use glam::Vec2;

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
    strain: Vec2,
    group: Option<ContainerId>,
    z: i32,
}
impl Glass {
    pub fn new(rect: Rect) -> Self {
        Self {
            rect,
            shape: Shape::Capsule,
            material: Material::clear(),
            strain: Vec2::ZERO,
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
    /// Convert a displacement from the shape's center back to its rest frame.
    pub fn local_offset(&self, delta: Vec2) -> Vec2 {
        let [a, b, d] = self.stretch_matrix();
        Vec2::new(d * delta.x - b * delta.y, a * delta.y - b * delta.x)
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
    layers: Vec<Layer>,
}
impl Default for Scene {
    fn default() -> Self {
        Self {
            light_degrees: -34.,
            layers: Vec::new(),
        }
    }
}
impl Scene {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_light_angle(&mut self, degrees: f32) {
        if degrees.is_finite() {
            self.light_degrees = degrees % 360.;
        }
    }
    /// The first visible part supplies the material. The container owns the Z order.
    /// Only use this ID with the scene that issued it.
    pub fn add_container(&mut self, spacing: f32, z: i32) -> ContainerId {
        let id = ContainerId(self.layers.len());
        self.layers.push(Layer {
            z,
            spacing: spacing.clamp(0., 512.),
            parts: Vec::new(),
        });
        id
    }
    /// Collapsed geometry during transitions contributes neither glass nor a shadow.
    pub fn add(&mut self, glass: Glass) {
        let r = glass.rect;
        if r.width <= 0. || r.height <= 0. || !r.center().is_finite() {
            return;
        }
        let id = glass
            .group
            .unwrap_or_else(|| self.add_container(0., glass.z));
        self.layers[id.0].parts.push(glass);
    }

    pub fn is_empty(&self) -> bool {
        self.layers.iter().all(|l| l.parts.is_empty())
    }
    /// Stable paint order, including for overlapping peers.
    pub fn layers(&self) -> Vec<&Layer> {
        let mut order: Vec<_> = self.layers.iter().filter(|l| !l.parts.is_empty()).collect();
        order.sort_by_key(|layer| layer.z);
        order
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

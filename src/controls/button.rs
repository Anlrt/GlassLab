use super::{Event, Surface};
use crate::optics::{Glass, Material, Rect, Shape};
#[cfg(feature = "drawing")]
use {
    super::Paint,
    crate::view::{Canvas, Group, Ink},
};

/// A momentary action. The hit shape stays stable while the glass animates.
/// Releasing outside cancels the click. An empty label allows custom icon ink.
#[derive(Clone, Copy, Debug)]
pub struct GlassButton<'a> {
    body: Surface,
    label: &'a str,
    accent: u32,
}

impl<'a> GlassButton<'a> {
    pub(crate) fn restyle(&mut self, next: Self) {
        self.label = next.label;
        self.accent = next.accent;
        self.body.restyle(next.body);
    }

    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            body: Surface::clear(),
            accent: 0xf4faff,
        }
    }

    pub fn material(mut self, material: Material) -> Self {
        self.body.set_material(Some(material));
        self
    }

    /// Use the same contour for pointer input, optical edges and focus.
    pub fn shape(mut self, shape: Shape) -> Self {
        self.body = self.body.shape(shape);
        self
    }

    pub(crate) fn hit_shape(&self) -> Shape {
        self.body.hit_shape()
    }

    /// Lift into a transparent lens on press. See [Surface::interactive].
    pub fn interactive(self) -> Self {
        self.interactive_with(Material::lens())
    }

    /// Use a custom engaged appearance with the same press and release motion.
    pub fn interactive_with(mut self, engaged: Material) -> Self {
        self.body = self.body.interactive_with(engaged);
        self
    }

    pub fn accent(mut self, rgb: u32) -> Self {
        self.accent = rgb;
        self
    }

    pub fn label(&self) -> &'a str {
        self.label
    }

    pub fn enabled(&self) -> bool {
        self.body.enabled()
    }
    pub fn focused(&self) -> bool {
        self.body.focused()
    }
    pub fn hovered(&self) -> bool {
        self.body.hovered()
    }
    pub fn pressed(&self) -> bool {
        self.body.pressed()
    }
    pub fn reduced_motion(&self) -> bool {
        self.body.reduced_motion()
    }
    pub fn set_enabled(&mut self, enabled: bool) {
        self.body.set_enabled(enabled);
    }
    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.body.set_reduced_motion(reduced);
    }

    /// Returns Some(()) once per completed click or focused Activate.
    pub fn interact(&mut self, bounds: Rect, event: Event) -> Option<()> {
        self.body.interact(bounds, event)
    }

    pub fn step(&mut self, dt: f32) -> bool {
        self.body.step(dt)
    }

    /// The current glass shape, also suitable for custom foreground painting.
    pub fn surface(&self, bounds: Rect) -> Glass {
        self.body
            .lens(bounds)
            .expect("a GlassButton always has a material")
    }
}

#[cfg(feature = "drawing")]
impl Paint for GlassButton<'_> {
    fn focused(&self) -> bool {
        self.focused()
    }

    fn focus_geometry(&self, bounds: Rect) -> (Rect, Shape) {
        (bounds, self.hit_shape())
    }

    fn lens(&self, bounds: Rect) -> Option<Glass> {
        Some(self.surface(bounds))
    }
    fn paint_front(&self, c: &mut Canvas, bounds: Rect) {
        let r = self.body.visual_rect(bounds);
        let opacity = if self.enabled() { 1. } else { 0.42 };
        let appearance = c.appearance();
        if appearance.reduce_transparency || appearance.increase_contrast {
            // A solid surface no longer changes refraction on press.
            // Keep a visible response even with the motion spring disabled.
            let down = self.pressed() && self.hovered();
            if self.hovered() || self.focused() {
                c.fill_shape(r, self.hit_shape(), Ink(self.accent, 0.05));
            }
            let pressure = if down {
                1.
            } else {
                self.body.pressure().clamp(0., 1.)
            };
            if self.enabled() && pressure > 0. {
                c.outline_shape(r, self.hit_shape(), 2.5, Ink(self.accent, pressure));
            }
        } else if self.hovered() || self.focused() {
            let alpha = if self.body.interactive_lens() && !self.reduced_motion() {
                // Let the lens itself provide the pressed appearance.
                0.08 * (1. - self.body.pressure().clamp(0., 1.))
            } else if self.pressed() && self.hovered() {
                0.21
            } else {
                0.08
            };
            if alpha > 0. {
                c.fill_shape(r, self.hit_shape(), Ink(self.accent, alpha));
            }
        }
        if !self.label.is_empty() {
            c.text(
                self.label,
                r.center().to_array(),
                (r.height * 0.38).min(24.),
                Ink(self.accent, opacity),
                true,
                0.5,
            );
        }
    }
}

/// A glass surface with a local origin. Its children are painted by the host.
/// A panel does not clip content or capture input.
#[derive(Clone, Copy, Debug)]
pub struct GlassPanel {
    shape: Shape,
    material: Material,
}

impl Default for GlassPanel {
    fn default() -> Self {
        Self {
            shape: Shape::Rounded(32.),
            material: crate::Profile::matte().material(),
        }
    }
}

impl GlassPanel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn radius(self, points: f32) -> Self {
        self.shape(Shape::Rounded(points.max(0.)))
    }

    pub fn shape(mut self, shape: Shape) -> Self {
        self.shape = shape;
        self
    }

    pub fn material(mut self, material: Material) -> Self {
        self.material = material;
        self
    }

    pub fn surface(&self, bounds: Rect) -> Glass {
        Glass::new(bounds).shape(self.shape).material(self.material)
    }

    #[cfg(feature = "drawing")]
    pub fn draw(&self, group: &mut Group<'_>, bounds: Rect, children: impl FnOnce(&mut Group<'_>)) {
        group.surface(self.surface(bounds), children);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::optics::Vec2;
    const R: Rect = Rect::new(20., 40., 110., 42.);

    #[test]
    fn click_requires_release_inside_and_activation_requires_focus() {
        let mut button = GlassButton::new("Save");
        let p = R.center();
        assert_eq!(button.interact(R, Event::Activate), None);
        button.interact(R, Event::Press(p));
        assert_eq!(button.interact(R, Event::Release(Vec2::ZERO)), None);
        button.interact(R, Event::Press(p));
        button.interact(R, Event::Move(Vec2::ZERO));
        assert!(button.pressed() && !button.hovered());
        assert_eq!(button.interact(R, Event::Release(p)), Some(()));
        assert_eq!(button.interact(R, Event::Release(p)), None);
        button.interact(R, Event::Focus(true));
        assert_eq!(button.interact(R, Event::Activate), Some(()));
        button.set_enabled(false);
        assert_eq!(button.interact(R, Event::Activate), None);
        assert!(!button.step(1. / 60.));
    }

    #[test]
    fn pointer_capture_and_keyboard_actions_do_not_double_fire() {
        let mut button = GlassButton::new("Apply");
        let offset = Vec2::new(87., 54.);
        let down = Event::Press(R.center() + offset).local(offset);
        button.interact(R, Event::Focus(true));
        button.interact(R, down);
        assert_eq!(button.interact(R, Event::Activate), None);
        assert!(button.step(0.02));
        assert!(button.surface(R).rect.width < R.width);
        button.interact(R, Event::Focus(false));
        assert_eq!(button.interact(R, Event::Release(R.center())), None);
        button.set_reduced_motion(true);
        assert_eq!(button.surface(R).rect, R);
        button.interact(R, down);
        button.interact(R, Event::Move(Vec2::NAN));
        assert!(!button.pressed());
        assert_eq!(button.interact(R, Event::Release(R.center())), None);
    }
}

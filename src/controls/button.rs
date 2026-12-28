use super::{Event, Gesture, Interaction};
use crate::optics::{Animated, Glass, Material, Rect, Shape, Spring, Vec2};
#[cfg(feature = "drawing")]
use {
    super::Paint,
    crate::view::{Canvas, Group, Ink},
};

/// A momentary action. The hit shape stays stable while the glass compresses.
/// Releasing outside cancels the click. An empty label allows custom icon ink.
#[derive(Clone, Copy, Debug)]
pub struct GlassButton<'a> {
    input: Interaction,
    label: &'a str,
    material: Material,
    pressure: Animated,
    accent: u32,
}

impl<'a> GlassButton<'a> {
    control_input!();

    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            input: Interaction::default(),
            material: Material::clear(),
            accent: 0xf4faff,
            pressure: Animated::new(0., Spring::SNAPPY),
        }
    }

    pub fn material(mut self, material: Material) -> Self {
        self.material = material;
        self
    }

    pub fn accent(mut self, rgb: u32) -> Self {
        self.accent = rgb;
        self
    }

    pub fn label(&self) -> &'a str {
        self.label
    }

    /// Returns Some(()) once per completed click or focused Activate.
    pub fn interact(&mut self, bounds: Rect, event: Event) -> Option<()> {
        let hit = bounds.width > 0.
            && bounds.height > 0.
            && event
                .position()
                .is_some_and(|p| Glass::new(bounds).contains(p));
        let action = self.input.route(event, hit);
        let activated =
            matches!(action, Gesture::Activate) || (hit && matches!(action, Gesture::Release(_)));
        if activated && !self.reduced_motion() {
            // Even a click completed between frames gives tactile feedback.
            self.pressure.snap(1.);
        }
        let down = self.pressed() && self.hovered();
        self.pressure.animate_to(
            if down { 1. } else { 0. },
            if down {
                Spring::INTERACTIVE
            } else {
                Spring::new(0.31, 0.22)
            },
        );
        if self.reduced_motion() {
            self.settle();
        }
        activated.then_some(())
    }

    fn settle(&mut self) {
        self.pressure.snap(0.);
    }

    pub fn step(&mut self, dt: f32) -> bool {
        self.pressure.step(dt)
    }

    /// The current glass shape, also suitable for custom foreground painting.
    pub fn surface(&self, bounds: Rect) -> Glass {
        let press = self.pressure.value;
        let size = Vec2::new(bounds.width, bounds.height);
        let mut m = self.material;
        m.shadow.offset_y *= 1. - press * 0.65;
        m.shadow.opacity *= 1. - press * 0.52;
        if !self.enabled() {
            m.dim = m.dim.max(0.55);
            m.specular *= 0.25;
        } else if self.hovered() {
            m.specular = (m.specular + 0.10).min(1.);
        }
        Glass::new(Rect::centered(bounds.center(), size * (1. - 0.056 * press))).material(m)
    }
}

#[cfg(feature = "drawing")]
impl Paint for GlassButton<'_> {
    fn focused(&self) -> bool {
        self.focused()
    }
    fn lens(&self, bounds: Rect) -> Option<Glass> {
        Some(self.surface(bounds))
    }
    fn paint_front(&self, c: &mut Canvas, bounds: Rect) {
        let r = self.surface(bounds).rect;
        let opacity = if self.enabled() { 1. } else { 0.42 };
        if self.hovered() || self.focused() {
            let alpha = if self.pressed() && self.hovered() {
                0.21
            } else {
                0.08
            };
            c.fill(r, r.height * 0.5, Ink(self.accent, alpha));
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
    radius: f32,
    material: Material,
}

impl Default for GlassPanel {
    fn default() -> Self {
        Self {
            radius: 32.,
            material: crate::Profile::matte().material(),
        }
    }
}

impl GlassPanel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn radius(mut self, points: f32) -> Self {
        self.radius = points.max(0.);
        self
    }

    pub fn material(mut self, material: Material) -> Self {
        self.material = material;
        self
    }

    pub fn surface(&self, bounds: Rect) -> Glass {
        Glass::new(bounds)
            .shape(Shape::Rounded(self.radius))
            .material(self.material)
    }

    #[cfg(feature = "drawing")]
    pub fn draw(&self, group: &mut Group<'_>, bounds: Rect, children: impl FnOnce(&mut Group<'_>)) {
        group.surface(self.surface(bounds), children);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

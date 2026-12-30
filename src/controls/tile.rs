//! A quick-setting toggle with independent icon, title and status layers.
use super::{Event, Gesture, Interaction};
use crate::optics::{Animated, Color, Glass, Material, Rect, Spring, Vec2};
#[cfg(feature = "drawing")]
use {
    super::Paint,
    crate::view::{Canvas, Ink},
};

/// A two-state capsule. Choose bounds wide enough for your longest label.
/// The optional status line crossfades through zero on a state change.
#[derive(Clone, Copy, Debug)]
pub struct GlassTile<'a> {
    input: Interaction,
    title: &'a str,
    status: Option<[&'a str; 2]>,
    accent: u32,
    level: Animated,
}

impl<'a> GlassTile<'a> {
    pub(crate) fn restyle(&mut self, next: Self) {
        self.title = next.title;
        self.status = next.status;
        self.accent = next.accent;
    }

    control_input!();

    pub fn new(title: &'a str, value: bool) -> Self {
        Self {
            input: Interaction::default(),
            title,
            status: None,
            accent: 0x99ffed,
            level: Animated::new(value as u8 as f32, Spring::SNAPPY),
        }
    }

    pub fn title(&self) -> &'a str {
        self.title
    }

    pub fn status(mut self, off: &'a str, on: &'a str) -> Self {
        self.status = Some([off, on]);
        self
    }

    pub fn accent(mut self, rgb: u32) -> Self {
        self.accent = rgb;
        self
    }

    pub fn value(&self) -> bool {
        self.level.target > 0.5
    }
    pub fn preview(&self) -> bool {
        self.value()
    }
    /// Animated intensity, including small overshoots.
    pub fn position(&self) -> f32 {
        self.level.value
    }
    pub fn set_value(&mut self, value: bool) {
        self.input.route(Event::Cancel, false);
        self.animate(value, Spring::SNAPPY);
    }

    fn animate(&mut self, value: bool, spring: Spring) {
        self.level.animate_to(value as u8 as f32, spring);
        if self.reduced_motion() {
            self.settle();
        }
    }

    pub fn toggle(&mut self) {
        self.animate(!self.value(), Spring::new(0.36, 0.35));
    }

    fn settle(&mut self) {
        self.level.snap(self.level.target);
    }
    pub fn step(&mut self, dt: f32) -> bool {
        self.level.step(dt)
    }

    /// Click or Activate toggles. Directional steps explicitly set off or on.
    pub fn interact(&mut self, bounds: Rect, event: Event) -> Option<bool> {
        let hit = bounds.width > 0.
            && bounds.height > 0.
            && event
                .position()
                .is_some_and(|p| Glass::new(bounds).contains(p));
        let before = self.value();
        match self.input.route(event, hit) {
            Gesture::Release(_) if hit => self.toggle(),
            Gesture::Activate => self.toggle(),
            Gesture::Step(n) => self.animate(n > 0, Spring::SNAPPY),
            _ => return None,
        }
        (self.value() != before).then(|| self.value())
    }

    fn geometry(r: Rect) -> (Vec2, f32) {
        let s = r.height.min(r.width).max(0.) / 82.;
        (Vec2::new(r.x + 44. * s, r.center().y), s)
    }

    /// The optional matte badge for applications composing their own planes.
    /// Place this alongside the parent background and below the capsule.
    pub fn badge(&self, bounds: Rect, frost: f32) -> Option<Glass> {
        let off = 1. - self.position().clamp(0., 1.);
        if off <= 0. {
            return None;
        }
        let (p, s) = Self::geometry(bounds);
        let mut m = Material::clear();
        m.frost = frost.max(18.);
        m.dim = 0.32;
        m.depth = 8.;
        m.specular = 0.34 * off;
        m.shadow.opacity = 0.;
        m.tint = Some(Color::hex(0xd7faff).with_alpha(0.18));
        Some(Glass::new(Rect::centered(p, Vec2::splat(56. * s))).material(m))
    }

    /// Paint the active badge, title and optional detail, delegating the
    /// symbol to the host. The callback receives center, size and contrast ink.
    #[cfg(feature = "drawing")]
    pub fn paint_icon(
        &self,
        c: &mut Canvas,
        r: Rect,
        icon: impl FnOnce(&mut Canvas, Vec2, f32, Ink),
    ) {
        self.paint_icon_fitted(c, r, None, 1., icon);
    }

    /// Keep a one-line caption and status within the right shoulder.
    /// Without font metrics the host remains responsible for label length.
    #[cfg(feature = "drawing")]
    pub fn paint_icon_fitted(
        &self,
        c: &mut Canvas,
        r: Rect,
        metrics: Option<&crate::view::TextMetrics>,
        scale: f32,
        icon: impl FnOnce(&mut Canvas, Vec2, f32, Ink),
    ) {
        let (p, s) = Self::geometry(r);
        let on = self.position().clamp(0., 1.);
        let opacity = if self.enabled() { 1. } else { 0.44 };
        let white = Ink(0xf8fcff, opacity);
        let appearance = c.appearance();
        if appearance.increase_contrast || appearance.reduce_transparency {
            if self.pressed() && self.hovered() {
                c.outline(r, r.height * 0.5, 2.5, white);
            }
            // The off-state badge behind the tile disappears when the
            // capsule becomes solid. Restore its silhouette in foreground ink.
            if on < 1. {
                c.outline(
                    Rect::centered(p, Vec2::splat(56. * s)),
                    28. * s,
                    2. * s,
                    Ink(0xd3e0f6, opacity * (1. - on)),
                );
            }
        }
        if on > 0. {
            c.dot(p.x, p.y, 28. * s, Ink(self.accent, on * opacity));
        }
        let ink = if on > 0.25 {
            Ink(0x072331, opacity)
        } else {
            white
        };
        icon(
            c,
            p,
            (28. - 3. * (on * std::f32::consts::PI).sin()) * s,
            ink,
        );
        let left = p.x + 40. * s;
        let fit = |text, size, bold| match metrics {
            Some(fonts) => fonts.ellipsize(text, size, bold, scale, r.width - 100. * s),
            None => std::borrow::Cow::Borrowed(text),
        };
        if let Some(labels) = self.status {
            c.text(
                &fit(self.title, 16. * s, true),
                [left, p.y - 12. * s],
                16. * s,
                white,
                true,
                0.,
            );
            let status = labels[usize::from(on >= 0.5)];
            c.text(
                &fit(status, 15. * s, false),
                [left, p.y + 10. * s],
                15. * s,
                Ink(
                    if appearance.increase_contrast {
                        0xffffff
                    } else {
                        0xd3e0f6
                    },
                    (2. * on - 1.).abs() * opacity,
                ),
                false,
                0.,
            );
        } else {
            c.text(
                &fit(self.title, 19. * s, true),
                [left, p.y - s],
                19. * s,
                white,
                true,
                0.,
            );
        }
    }
}

#[cfg(feature = "drawing")]
impl Paint for GlassTile<'_> {
    fn focused(&self) -> bool {
        self.focused()
    }
    fn paint_base(&self, c: &mut Canvas, bounds: Rect) {
        // A flat inset lets the default batched path share the optical pass.
        let (p, s) = Self::geometry(bounds);
        c.dot(
            p.x,
            p.y,
            28. * s,
            Ink(0xc3ebff, 0.18 * (1. - self.position().clamp(0., 1.))),
        );
    }
    fn lens(&self, bounds: Rect) -> Option<Glass> {
        let mut m = Material::clear();
        m.depth = 15.;
        m.shadow.offset_y = 3.;
        m.shadow.blur = 9.;
        m.specular = if self.hovered() { 0.65 } else { 0.54 };
        if self.pressed() && self.hovered() {
            m.dim = 0.20;
        }
        Some(Glass::new(bounds).material(m))
    }
    fn paint_front(&self, c: &mut Canvas, bounds: Rect) {
        self.paint_icon(c, bounds, |c, p, size, ink| {
            if self.position() >= 0.5 {
                c.line(
                    (p + Vec2::new(-0.34, 0.) * size).to_array(),
                    (p + Vec2::new(-0.08, 0.24) * size).to_array(),
                    0.11 * size,
                    ink,
                );
                c.line(
                    (p + Vec2::new(-0.08, 0.24) * size).to_array(),
                    (p + Vec2::new(0.36, -0.25) * size).to_array(),
                    0.11 * size,
                    ink,
                );
            } else {
                c.line(
                    [p.x - size * 0.25, p.y],
                    [p.x + size * 0.25, p.y],
                    0.11 * size,
                    ink,
                );
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tile_commits_once_and_can_reverse_while_animating() {
        let mut wifi = GlassTile::new("Wi-Fi", false).status("Off", "Home");
        let r = Rect::new(10., 10., 182., 82.);
        wifi.interact(r, Event::Press(r.center()));
        assert_eq!(wifi.interact(r, Event::Release(Vec2::ZERO)), None);
        wifi.interact(r, Event::Focus(true));
        assert_eq!(wifi.interact(r, Event::Activate), Some(true));
        assert_eq!(wifi.interact(r, Event::Step(1)), None);
        wifi.step(0.02);
        let level = wifi.position();
        assert_eq!(wifi.interact(r, Event::Step(-1)), Some(false));
        assert_eq!(wifi.position(), level);
        wifi.set_reduced_motion(true);
        assert!(wifi.badge(r, 16.).is_some());
        wifi.interact(r, Event::Press(r.center()));
        wifi.set_enabled(false);
        assert_eq!(wifi.interact(r, Event::Release(r.center())), None);
        assert!(!wifi.step(0.016));
    }
}

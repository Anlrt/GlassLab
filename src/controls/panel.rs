//! Control Panel optics and motion for hosts with custom layout and icons.
//! All values are local to a screen. Nothing changes the library-wide defaults.
//!
//! ```
//! use glass_lab::{controls::{PanelStyle, PanelPart, PanelRail}, optics::Rect};
//! let style = PanelStyle::default().tint(0xe20632, 1.);
//! let wifi = style.button(PanelPart::Tile, "Wi-Fi");
//! let media = style.panel(PanelPart::Media);
//! let mut volume = PanelRail::new(0.65);
//! volume.adjust(0.04);
//! volume.step(1. / 60., false);
//! let thumb = volume.lens(Rect::new(12., 40., 240., 10.));
//! assert!(thumb.is_some());
//! ```
use super::{GlassButton, GlassPanel};
use crate::optics::{
    Animated, Color, Glass, GlassRole, Material, Rect, Refraction, Shape, Spring, Vec2,
};

/// Visual role of a supporting surface. The raised handle uses [PanelRail::lens].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelPart {
    Header,
    Tile,
    Media,
    Rail,
}

impl PanelPart {
    /// Share the silhouette between hit testing, foreground fills and glass.
    /// Use the entrance scale for painting and 1 for the resting hit target.
    pub fn shape(self, scale: f32) -> Shape {
        match self {
            Self::Header | Self::Tile => Shape::Capsule,
            Self::Media => Shape::Rounded(40. * scale),
            Self::Rail => Shape::Rounded(32. * scale),
        }
    }
}

/// A frosted panel over dimmed artwork. Supply animated fractions directly
/// or use the defaults. Override an individual result with `.material(...)`.
#[derive(Clone, Copy, Debug)]
pub struct PanelStyle {
    clarity: f32,
    color: u32,
    tint: f32,
    adaptation: f32,
    reveal: f32,
}

impl Default for PanelStyle {
    fn default() -> Self {
        Self {
            clarity: 0.,
            color: 0xffffff,
            tint: 0.,
            adaptation: 0.23,
            reveal: 1.,
        }
    }
}

fn fraction(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0., 1.)
    } else {
        0.
    }
}

impl PanelStyle {
    /// Zero is frosted, one is clear. Also moves both refraction bands.
    pub fn clarity(mut self, amount: f32) -> Self {
        self.clarity = fraction(amount);
        self
    }

    /// Blend from a neutral glaze to a colour. Media receives more pigment.
    pub fn tint(mut self, rgb: u32, amount: f32) -> Self {
        self.color = rgb;
        self.tint = fraction(amount);
        self
    }

    /// Suppress bright detail behind light ink. Use 0.72 for uncurated photos.
    pub fn adaptation(mut self, amount: f32) -> Self {
        self.adaptation = fraction(amount);
        self
    }

    /// Fade refraction, shadow, tint and blur together during a reveal.
    /// Omit the surface entirely once the fraction reaches zero.
    pub fn reveal(mut self, amount: f32) -> Self {
        self.reveal = fraction(amount);
        self
    }

    pub fn material(self, part: PanelPart) -> Material {
        let amount = self.reveal;
        let clear = self.clarity;
        let large = matches!(part, PanelPart::Media | PanelPart::Rail);
        let mut m = Material::clear().refractions(
            Refraction::new((9. + 6. * clear) * amount, 4.6),
            Refraction::new((20. + 3. * clear) * amount, 4.5),
        );
        m.refraction = 0.76 * amount;
        m.dispersion = 0.046;
        m.frost = (if large { 11. } else { 8. }) * (1. - clear) * amount;
        m.specular = (if large { 0.30 } else { 0.42 }) * amount;
        m.dim = 0.012 * amount;
        m.finish.transition = 7.5;
        m.finish.adaptation = self.adaptation * amount;
        m.finish.edge_frost = 0.04;
        m.finish.bleed = 0.034 * amount;
        m.finish.key = 1.24;
        m.finish.fill = 0.43;
        m.shadow.offset_y = 5.;
        m.shadow.blur = 9.;
        m.shadow.opacity = 0.044 * amount;
        let colored = if part == PanelPart::Media { 0.43 } else { 0.17 };
        let glaze = 0.012 - 0.007 * clear;
        m.tinted(Color::hex(0xffffff).with_alpha(amount * glaze))
            .mix(
                m.tinted(Color::hex(self.color).with_alpha(amount * colored)),
                self.tint,
            )
    }

    /// A backing sheet for custom content. Batch sibling surfaces before ink.
    pub fn panel(self, part: PanelPart) -> GlassPanel {
        GlassPanel::new()
            .shape(part.shape(1.))
            .material(self.material(part))
    }

    /// A pressable control suitable for a keyed [crate::ui::Node].
    pub fn button(self, part: PanelPart, label: &str) -> GlassButton<'_> {
        GlassButton::new(label)
            .shape(part.shape(1.))
            .material(self.material(part))
    }
}

/// Live, normalized slider for a Control Panel row. The host owns focus and
/// capture. Call [Self::set] for a drag, [Self::adjust] for steps, and
/// [Self::release] at pointer up. Submit the lens above the foreground ink.
#[derive(Clone, Copy, Debug)]
pub struct PanelRail {
    value: Animated,
    lift: Animated,
    rest: f32,
}

impl PanelRail {
    pub fn new(value: f32) -> Self {
        Self {
            value: Animated::new(fraction(value), Spring::INTERACTIVE),
            lift: Animated::new(0., Spring::SNAPPY),
            rest: 0.,
        }
    }

    /// The latest logical value, including any pending adjustment.
    pub fn target(&self) -> f32 {
        self.value.target
    }

    /// Animated fraction, including the spring's small overshoot.
    pub fn position(&self) -> f32 {
        self.value.value
    }

    /// Animated elevation. A lifted handle briefly overshoots one.
    pub fn lift(&self) -> f32 {
        self.lift.value
    }

    /// Update the model without pulsing the handle.
    pub fn sync(&mut self, value: f32) {
        if value.is_finite() {
            self.value.animate_to(fraction(value), Spring::INTERACTIVE);
        }
    }

    pub fn set(&mut self, value: f32) {
        if value.is_finite() {
            self.sync(value);
            self.rest = 0.32;
        }
    }

    pub fn adjust(&mut self, delta: f32) {
        self.set(self.target() + delta);
    }

    /// A click may begin and end between two refreshes.
    pub fn release(&mut self) {
        self.rest = if self.lift() < 0.35 { 0.09 } else { 0. };
    }

    /// Disarm the pulse on capture loss. The value is applied live.
    pub fn dismiss(&mut self) {
        self.rest = 0.;
    }

    /// Advance the spring. Paint the final frame even when this returns false.
    pub fn step(&mut self, dt: f32, held: bool) -> bool {
        let dt = if dt.is_finite() { dt.max(0.) } else { 0. };
        self.rest = (self.rest - dt).max(0.);
        self.lift.animate_to(
            if held || self.rest > 0. { 1. } else { 0. },
            Spring::new(0.28, 0.26),
        );
        self.lift.step(dt) | self.value.step(dt) | (self.rest > 0.)
    }

    /// Raise a clear thumb while editing. Track height controls its scale.
    pub fn lens(&self, track: Rect) -> Option<Glass> {
        self.revealed_lens(track, 1.)
    }

    /// The reveal fraction comes from the row entrance, independent of lift.
    /// The ends of the resting silhouette are flush with the track at 0 and 1.
    pub fn revealed_lens(&self, track: Rect, reveal: f32) -> Option<Glass> {
        let rise = self.lift() * fraction(reveal);
        if rise < 0.01 || track.width <= 0. || track.height <= 0. || !track.center().is_finite() {
            return None;
        }
        let v = fraction(self.position());
        let scale = track.height / 10.;
        let span = Vec2::new(
            ((10. + 39. * rise) * scale).min(track.width),
            (10. + 19. * rise) * scale,
        );
        let center = Vec2::new(
            track.x + span.x * 0.5 + (track.width - span.x) * v,
            track.center().y,
        );
        let mut m = Material::clear().refractions(
            Refraction::new(12. * rise, 3.),
            Refraction::new(1.2 * rise, 2.4),
        );
        m.refraction = 0.96 * rise;
        m.dispersion = 0.075;
        m.specular = rise;
        m.finish.key = 1.8;
        m.finish.fill = 1.65;
        m.shadow.offset_y = 4.;
        m.shadow.blur = 5.;
        m.shadow.opacity = 0.24 * rise;
        let speed = self.value.velocity.clamp(-4., 4.);
        Some(
            Glass::new(Rect::centered(center, span))
                .role(GlassRole::Handle)
                .material(m)
                .deform(Vec2::new(0.018 * speed.abs(), 0.))
                .flow(Vec2::new(-0.034 * speed, 0.)),
        )
    }

    /// Paint only the track. Batch the handles in the next glass pass.
    #[cfg(feature = "drawing")]
    pub fn paint_track(
        &self,
        canvas: &mut crate::view::Canvas,
        track: Rect,
        ink: crate::view::Ink,
    ) {
        use crate::view::Ink;
        let Ink(rgb, opacity) = ink;
        let v = fraction(self.position());
        let radius = track.height * 0.5;
        canvas.fill(track, radius, Ink(rgb, opacity * 0.126));
        if v > 0. {
            canvas.fill(
                Rect {
                    width: track.width * v,
                    ..track
                },
                radius,
                Ink(rgb, opacity * 0.94),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PanelPart::*;

    #[test]
    fn roles_keep_materials_local_and_allow_overrides() {
        let style = PanelStyle::default();
        let ruby = style.tint(0xe20632, 1.);
        let rect = Rect::new(0., 0., 180., 82.);
        assert_eq!(style.button(Header, "").surface(rect).material.frost, 8.);
        assert_eq!(ruby.material(Tile).tint.unwrap().alpha, 0.17);
        assert_eq!(ruby.material(Media).tint.unwrap().alpha, 0.43);
        assert_eq!(ruby.material(Rail).frost, 11.);
        assert_eq!(ruby.clarity(1.).material(Media).frost, 0.);
        assert!(style.material(Tile).tint.unwrap().alpha < 0.02);
        let m = ruby.adaptation(0.72).reveal(0.5).material(Rail);
        assert_eq!(m.frost, 5.5);
        assert_eq!(m.finish.adaptation, 0.36);
        let custom = ruby.panel(Media).material(Material::lens()).surface(rect);
        assert_eq!(custom.shape, Shape::Rounded(40.));
        assert_eq!(custom.material.depth, Material::lens().depth);
        assert_eq!(Material::clear().frost, 0.);
    }

    #[test]
    fn thumb_sleeps_and_does_not_consume_a_layer_at_rest() {
        let track = Rect::new(21., 40., 240., 10.);
        let mut r = PanelRail::new(0.2);
        r.sync(0.8);
        r.step(0.1, false);
        assert!(r.lens(track).is_none());
        r.adjust(0.05);
        r.release();
        r.step(1. / 60., false);
        let lens = r.lens(track).unwrap();
        assert_eq!(lens.role, GlassRole::Handle);
        assert!(r.revealed_lens(track, 0.).is_none());
        assert!(r.lens(Rect::new(0., 0., 0., 10.)).is_none());
        for v in [0., 1.] {
            r.set(v);
            for _ in 0..120 {
                r.step(1. / 60., true);
            }
            let rect = r.lens(track).unwrap().rect;
            assert_eq!(rect.x + rect.width * v, track.x + track.width * v);
            assert_eq!(
                r.lens(Rect {
                    width: 18.,
                    ..track
                })
                .unwrap()
                .rect
                .width,
                18.
            );
        }
        r.dismiss();
        assert!(!r.step(4., false));
        assert!(r.lens(track).is_none());
    }
}

//! Selection and drawing of a horizontal row of equal-width choices.
#[cfg(feature = "drawing")]
use super::Paint;
use super::{Event, Gesture, Interaction};
#[cfg(feature = "drawing")]
use crate::view::{Canvas, Ink};
use crate::{
    SegmentedMotion,
    optics::{Glass, GlassRole, Material, Rect, Vec2},
};

/// Geometry shared by selector hit testing and rendering.
///
/// Use this directly with [`SegmentedMotion`] to provide custom content such as
/// icons. For text choices and built-in interaction use [`SegmentedControl`].
#[derive(Clone, Copy, Debug)]
pub struct SegmentTrack {
    /// Bounds of the full row in logical points.
    pub rect: Rect,
    /// Number of choices. Zero uses a single cell for geometry.
    pub count: usize,
    /// Horizontal and vertical gap on each side of the resting lens.
    pub inset: Vec2,
}

impl SegmentTrack {
    /// Width of one choice in points.
    pub fn span(self) -> f32 {
        self.rect.width / self.count.max(1) as f32
    }

    /// Horizontal center of a choice, including intermediate positions.
    pub fn center(self, slot: f32) -> f32 {
        self.rect.x + (slot + 0.5) * self.span()
    }

    /// Continuous, unclamped position in choice units.
    pub fn index(self, x: f32) -> f32 {
        if self.span() > 0. {
            (x - self.center(0.)) / self.span()
        } else {
            0.
        }
    }

    /// The animated contour for both painting and hit testing, including
    /// the part of a held lens that extends beyond the track.
    pub fn lens(self, motion: &SegmentedMotion) -> Glass {
        let pressure = motion.pressure();
        let travel = motion.travel();
        let wobble = motion.wobble();
        let clarity = 1. - (1. - pressure) * (1. - travel).powi(2);
        let width = (self.span() - self.inset.x.max(0.) * 2.).max(0.);
        let height = (self.rect.height - self.inset.y.max(0.) * 2.).max(0.);
        let shift = motion.velocity();
        let shear = 0.095 * shift / shift.hypot(6.);
        // Only a deliberate hold can extend outside the rail. Allow for the
        // small shear at the rounded ends even when crossing several slots.
        // A bounded position alone hides the spring at both end stops.
        // Keep the delayed compression and rebound in the silhouette too.
        let slide = width * (0.04 * travel + 0.175 * wobble);
        let moving_h = height * (1. - 0.025 * travel - 0.105 * wobble);
        let half = (width + slide + shear.abs() * moving_h) * 0.5;
        let left = self.rect.x + half;
        let right = self.rect.x + self.rect.width - half;
        let x = if left < right {
            self.center(motion.position()).clamp(left, right)
        } else {
            self.rect.center().x
        };
        let size = Vec2::new(
            width + slide * (1. - pressure * 0.38) + width * 0.40 * pressure,
            moving_h + height * 0.56 * pressure,
        );
        let mut m = Material::clear();
        // Let the rim refract the captions in transit. At rest the selected
        // caption remains sharp even on a small, low-DPI display.
        m.depth = 0.14 * height + 9. * clarity;
        m.refraction = 0.12 + 0.70 * clarity;
        m.specular = 0.44 + 0.12 * clarity;
        m.dispersion = 0.24;
        m.shadow.offset_y = 2. + pressure;
        m.shadow.blur = 6. + 2. * pressure;
        m.shadow.opacity = 0.24;
        Glass::new(Rect::centered(Vec2::new(x, self.rect.center().y), size))
            .role(GlassRole::Overlay)
            .flow(Vec2::X * shear)
            .material(m)
    }

    /// Paint the backing tint and return the lens to place over the labels.
    /// Use the same lens with `Canvas::tint_through` for moving highlights.
    /// Set `layered` to false for flat rendering without the glass pass.
    #[cfg(feature = "drawing")]
    pub fn paint(
        self,
        motion: &SegmentedMotion,
        rails: &mut Canvas,
        tint: Ink,
        layered: bool,
    ) -> Glass {
        let glass = self.lens(motion);
        let r = glass.rect;
        let appearance = rails.appearance();
        if appearance.reduce_transparency || appearance.increase_contrast {
            // Put the opaque selection *below* the glyphs. The overlay can
            // then trace the moving lens without obscuring a partial label.
            rails.fill(r, r.height * 0.5, Ink(0x154f62, 1.));
            if !layered && appearance.increase_contrast {
                rails.outline(r, r.height * 0.5, 1.5, Ink(0x99ffed, 1.));
            }
            return glass;
        }
        let opacity = tint.1 * (1. - motion.pressure()) * (1. - motion.travel()).powi(2);
        // Keep the simplified path visible when there is no optical surface.
        let opacity = if layered { opacity } else { opacity.max(0.10) };
        if opacity > 0.001 {
            rails.fill(r, r.height * 0.5, Ink(tint.0, opacity));
        }
        glass
    }
}

/// A row of borrowed text choices with a draggable glass lens.
///
/// Keep the bounds in the same logical coordinates for `interact` and drawing.
/// A bare cell previews on press and commits on release. Dragging the lens
/// preserves the grab point. Focused steps stop at either end and activation
/// cycles to the next choice. An empty slice draws nothing and ignores input.
///
/// ```
/// use glass_lab::{controls::{Event, SegmentedControl}, optics::Rect};
/// let mut mode = SegmentedControl::new(&["Clear", "Frosted"], 0);
/// let row = Rect::new(0., 0., 280., 46.);
/// mode.interact(row, Event::Focus(true));
/// assert_eq!(mode.interact(row, Event::Step(1)), Some(1));
/// assert_eq!(mode.value(), 1);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct SegmentedControl<'a> {
    labels: &'a [&'a str],
    inset: Option<Vec2>,
    input: Interaction,
    motion: SegmentedMotion,
    #[cfg(feature = "drawing")]
    on_glass: bool,
    #[cfg(feature = "drawing")]
    accent: u32,
}

impl<'a> SegmentedControl<'a> {
    pub(crate) fn choices(&self) -> &[&str] {
        self.labels
    }
    pub(crate) fn restyle(&mut self, next: Self) {
        self.labels = next.labels;
        self.inset = next.inset;
        #[cfg(feature = "drawing")]
        {
            self.accent = next.accent;
            self.on_glass = next.on_glass;
        }
    }

    /// Start at rest, clamping the initial index to the available choices.
    pub fn new(labels: &'a [&'a str], selection: usize) -> Self {
        Self {
            labels,
            inset: None,
            input: Interaction::default(),
            motion: SegmentedMotion::new(selection.min(labels.len().saturating_sub(1))),
            #[cfg(feature = "drawing")]
            on_glass: false,
            #[cfg(feature = "drawing")]
            accent: 0x99ffed,
        }
    }

    control_input!();

    /// Present this selector on a host-supplied glass track. Omit the
    /// duplicate dark fill and let the thumb sample the artwork and labels.
    #[cfg(feature = "drawing")]
    pub fn on_glass(mut self) -> Self {
        self.on_glass = true;
        self
    }

    /// Keep a host-painted track and the pointer lens on the same insets.
    pub fn inset(mut self, inset: Vec2) -> Self {
        self.inset = inset.is_finite().then(|| inset.max(Vec2::ZERO));
        self
    }

    /// Set the sRGB label color inside the moving lens (0xRRGGBB).
    #[cfg(feature = "drawing")]
    pub fn accent(mut self, rgb: u32) -> Self {
        self.accent = rgb;
        self
    }

    /// Last committed index, or zero when there are no choices.
    pub fn value(&self) -> usize {
        self.motion.selection()
    }

    /// The candidate index at the pointer, independent of animation lag.
    pub fn preview(&self) -> usize {
        self.motion.preview()
    }

    /// Synchronize from the host, abandoning any active drag without an event.
    pub fn set_value(&mut self, value: usize) {
        if self.pressed() {
            self.interact(Rect::new(0., 0., 0., 0.), Event::Cancel);
        }
        self.motion
            .select(value.min(self.labels.len().saturating_sub(1)));
        if self.input.reduced_motion() {
            self.settle();
        }
    }

    fn settle(&mut self) {
        self.motion.settle();
    }

    /// Current motion, suitable for a custom track or live material preview.
    pub fn motion(&self) -> &SegmentedMotion {
        &self.motion
    }

    /// Returns geometry in the host's local coordinate space.
    pub fn track(&self, bounds: Rect) -> SegmentTrack {
        let count = self.labels.len();
        let gap = Vec2::new(2.5, 3.);
        let cell = Vec2::new(bounds.width / count.max(1) as f32, bounds.height);
        SegmentTrack {
            rect: bounds,
            count,
            inset: self
                .inset
                .map_or_else(|| gap.min(cell * 0.1), |gap| gap.min(cell * 0.45)),
        }
    }

    /// Hit test the row and any overhanging part of the animated lens.
    pub fn contains(&self, bounds: Rect, p: Vec2) -> bool {
        !self.labels.is_empty()
            && bounds.width > 0.
            && bounds.height > 0.
            && (Glass::new(bounds).contains(p) || self.track(bounds).lens(&self.motion).contains(p))
    }

    /// Returns a new selection once per change. Captured drags can leave
    /// the row and still reach both endpoints. Cancel rolls back the preview.
    pub fn interact(&mut self, bounds: Rect, event: Event) -> Option<usize> {
        if self.labels.is_empty() {
            return None;
        }
        let track = self.track(bounds);
        let hit = event.position().is_some_and(|p| self.contains(bounds, p));
        let old = self.value();
        match self.input.route(event, hit) {
            Gesture::Press(p) => {
                let x = track.index(p.x);
                let grab = if track.lens(&self.motion).contains(p) {
                    x
                } else {
                    self.motion.position()
                };
                self.motion.grab(grab);
                self.motion.drag_to(x, track.count);
            }
            Gesture::Drag(p) => self.motion.drag_to(track.index(p.x), track.count),
            Gesture::Release(p) => {
                self.motion.drag_to(track.index(p.x), track.count);
                self.motion.release();
            }
            Gesture::Step(n) => self
                .motion
                .select(old.saturating_add_signed(n as isize).min(track.count - 1)),
            Gesture::Activate => self.motion.select((old + 1) % track.count),
            Gesture::Cancel => self.motion.cancel(),
            Gesture::None => return None,
        }
        if self.input.reduced_motion() {
            self.settle();
        }
        (self.value() != old).then(|| self.value())
    }

    /// Advance the lens in seconds. A resting control needs no more frames.
    pub fn step(&mut self, dt: f32) -> bool {
        !self.input.reduced_motion() && self.motion.step(dt)
    }
}

#[cfg(feature = "drawing")]
impl Paint for SegmentedControl<'_> {
    fn focused(&self) -> bool {
        self.input.focused()
    }

    fn paint_base(&self, c: &mut Canvas, bounds: Rect) {
        if self.labels.is_empty() || bounds.width <= 0. || bounds.height <= 0. {
            return;
        }
        let track = self.track(bounds);
        let alpha = if self.enabled() { 1. } else { 0.42 };
        let appearance = c.appearance();
        if !self.on_glass {
            let backing = if appearance.reduce_transparency || appearance.increase_contrast {
                Ink(0x071832, 1.)
            } else {
                let row_alpha = if self.hovered() { 0.48 } else { 0.38 };
                Ink(0x000b1d, row_alpha * alpha)
            };
            c.fill(bounds, bounds.height * 0.5, backing);
        }
        let (tint, label, max_size) = if self.on_glass {
            (Ink(0x4fcced, 0.085 * alpha), 0xe7f4ff, 20.0_f32)
        } else {
            (Ink(0xb4e3ff, 0.18 * alpha), 0xb7c9e6, 16.0_f32)
        };
        let lens = track.paint(&self.motion, c, tint, self.enabled());
        let label = if appearance.increase_contrast {
            0xffffff
        } else {
            label
        };
        let size = max_size.min(bounds.height * 0.38).min(track.span() * 0.36);
        c.tint_through(&lens, Ink(self.accent, 1.), |text| {
            for (index, caption) in self.labels.iter().enumerate() {
                let center = [track.center(index as f32), bounds.center().y - 1.];
                text.text(caption, center, size, Ink(label, alpha), true, 0.5);
            }
        });
    }

    fn lens(&self, bounds: Rect) -> Option<Glass> {
        (self.enabled() && !self.labels.is_empty() && bounds.width > 0. && bounds.height > 0.).then(
            || {
                let mut glass = self.track(bounds).lens(&self.motion);
                if self.on_glass {
                    let travel = self.motion.pressure().max(self.motion.travel());
                    let mut rest = Material::lens();
                    rest.depth = 13.;
                    rest.refraction = 0.63;
                    rest.finish.outer.depth = 3.;
                    glass.material = rest.mix(Material::lens(), travel);
                }
                glass
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: Rect = Rect::new(30., 8., 300., 46.);
    const LEFT: Vec2 = Vec2::new(80., 31.);
    const RIGHT: Vec2 = Vec2::new(280., 31.);

    fn choices() -> SegmentedControl<'static> {
        SegmentedControl::new(&["One", "Two", "Three"], 0)
    }

    #[test]
    fn commits_once_on_release_using_the_last_pointer_location() {
        let mut row = choices();
        let origin = Vec2::new(140., 220.);
        let at = LEFT + Vec2::X * 33.;
        row.interact(ROW, Event::Press(at + origin).local(origin));
        assert!(row.pressed());
        row.interact(ROW, Event::Move(at + Vec2::X * 40.));
        assert_eq!(row.preview(), 0);
        row.interact(ROW, Event::Move(at + Vec2::X * 100.));
        assert_eq!(row.preview(), 1);
        assert_eq!(row.value(), 0);
        let release = Event::Release(Vec2::new(800., -300.));
        assert_eq!(row.interact(ROW, release), Some(2));
        assert_eq!(row.interact(ROW, release), None);
        assert!(!row.pressed());
        assert_eq!(row.value(), 2);
    }

    #[test]
    fn cancelling_rolls_back_even_after_motion_is_disabled() {
        let mut row = choices();
        row.interact(ROW, Event::Press(RIGHT));
        assert_eq!(row.preview(), 2);
        assert!(row.step(0.03));
        row.set_reduced_motion(true);
        assert!(!row.step(1. / 60.));
        assert_eq!(row.motion().position(), 2.);
        assert_eq!(row.motion().pressure(), 0.);
        row.interact(ROW, Event::Move(ROW.center()));
        assert_eq!(row.motion().position(), 1.);
        assert_eq!(row.value(), 0);
        row.interact(ROW, Event::Focus(false));
        assert_eq!(row.motion().position(), 0.);
        assert_eq!(row.interact(ROW, Event::Release(RIGHT)), None);
        row.interact(ROW, Event::Press(RIGHT));
        row.set_enabled(false);
        assert!(!row.pressed());
        assert_eq!(row.preview(), 0);
        assert_eq!(row.interact(ROW, Event::Release(RIGHT)), None);
        row.set_enabled(true);
        row.interact(ROW, Event::Press(RIGHT));
        row.set_value(1);
        assert_eq!(row.interact(ROW, Event::Release(RIGHT)), None);
        assert_eq!(row.value(), 1);
    }

    #[test]
    fn keyboard_steps_clamp_and_retarget_without_resetting_motion() {
        let mut row = choices();
        assert_eq!(row.interact(ROW, Event::Step(1)), None);
        row.interact(ROW, Event::Focus(true));
        assert_eq!(row.interact(ROW, Event::Step(i32::MAX)), Some(2));
        assert_eq!(row.interact(ROW, Event::Step(1)), None);
        row.step(0.04);
        let velocity = row.motion().velocity();
        assert!(velocity > 0.);
        assert_eq!(row.interact(ROW, Event::Step(i32::MIN)), Some(0));
        assert_eq!(row.motion().velocity(), velocity);
        assert_eq!(row.interact(ROW, Event::Activate), Some(1));
        row.set_value(99);
        assert_eq!(row.interact(ROW, Event::Activate), Some(0));
        for _ in 0..120 {
            row.step(1. / 60.);
        }
        assert!(!row.step(0.));
        assert_eq!(row.motion().position(), 0.);
    }

    #[test]
    fn zero_or_one_choice_cannot_emit_a_change() {
        for labels in [&[][..], &["Only"]] {
            let mut row = SegmentedControl::new(labels, usize::MAX);
            for event in [
                Event::Focus(true),
                Event::Step(1),
                Event::Activate,
                Event::Press(RIGHT),
                Event::Release(LEFT),
            ] {
                assert_eq!(row.interact(ROW, event), None);
                assert_eq!(row.value(), 0);
            }
            let tiny = Rect::new(0., 0., 0.1, 25.);
            row.step(1. / 60.);
            let lens = row.track(tiny).lens(row.motion());
            assert!(lens.rect.center().is_finite());
        }
    }

    #[test]
    #[cfg(feature = "drawing")]
    fn changing_appearance_mid_drag_keeps_the_overlay_above_the_same_labels() {
        use crate::{optics::Appearance, view::Composition};
        let mut row = choices().on_glass();
        row.interact(ROW, Event::Focus(true));
        row.interact(ROW, Event::Press(LEFT));
        row.interact(ROW, Event::Move(RIGHT));
        row.step(0.03);
        let original = row.lens(ROW).unwrap().rect;
        for reduce_transparency in [false, true] {
            for increase_contrast in [false, true] {
                let mut frame = Composition::new((480, 120), 1.);
                frame.set_appearance(Appearance {
                    reduce_transparency,
                    increase_contrast,
                });
                row.draw(&mut frame.root(), ROW);
                let held = row.lens(ROW).unwrap();
                assert_eq!(held.role, GlassRole::Overlay);
                assert_eq!(held.rect, original);
                assert_eq!(frame.pass_count(), 2);
                assert!(row.focused() && row.pressed());
                assert_eq!(row.preview(), 2);
            }
        }
        assert_eq!(row.interact(ROW, Event::Release(RIGHT)), Some(2));
    }

    #[test]
    #[cfg(feature = "drawing")]
    fn labels_and_lens_form_two_passes_inside_a_translated_group() {
        use crate::view::Composition;
        let mut frame = Composition::new((800, 600), 1.5);
        let row = choices();
        frame
            .root()
            .group(Vec2::new(74., 120.), |group| row.draw(group, ROW));
        assert_eq!(frame.pass_count(), 2);
    }
}

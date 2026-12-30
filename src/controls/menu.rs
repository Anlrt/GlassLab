//! A persistent selection and an independent transient row highlight.
use super::{Event, Gesture, Interaction};
use crate::optics::{Animated, Color, Glass, Material, Rect, Shape, Spring, Vec2};
#[cfg(feature = "drawing")]
use {
    super::Paint,
    crate::view::{Canvas, Ink},
};

/// A transient menu lens. Its position is in row units, so a host can also
/// interpolate independently animated row centers, sizes and opacities.
#[derive(Clone, Copy, Debug)]
pub struct MenuMarker {
    row: Animated,
    strength: Animated,
}

impl Default for MenuMarker {
    fn default() -> Self {
        Self {
            row: Animated::new(0., Spring::SNAPPY),
            strength: Animated::new(0., Spring::SNAPPY),
        }
    }
}

impl MenuMarker {
    /// Move to another row, or brake and fade in place on pointer exit.
    pub fn target(&mut self, row: Option<usize>) {
        if let Some(row) = row {
            if self.strength.value <= 0.002 {
                self.row.snap(row as f32);
            }
            self.row.animate_to(row as f32, Spring::new(0.31, 0.25));
            self.strength.animate_to(1., Spring::new(0.27, 0.4));
        } else if self.shown() {
            self.row.animate_to(self.row.value, Spring::new(0.10, 0.));
            self.strength.animate_to(0., Spring::new(0.19, 0.));
        }
    }

    /// Whether a row is targeted, independent of fade progress.
    pub fn shown(&self) -> bool {
        self.strength.target != 0.
    }

    /// Interpolated row index, including slight overshoot.
    pub fn position(&self) -> f32 {
        self.row.value
    }

    /// Current reveal multiplier, including slight overshoot.
    pub fn strength(&self) -> f32 {
        self.strength.value
    }

    /// Settle immediately at the current target.
    pub fn settle(&mut self) {
        self.row.snap(self.row.target);
        self.strength.snap(self.strength.target);
    }

    /// Advance in seconds. Returns whether another frame is needed.
    pub fn step(&mut self, dt: f32) -> bool {
        self.row.step(dt) | self.strength.step(dt)
    }

    /// Shape at the interpolated row center. Supply the resting row size in
    /// logical points, the host's expansion scale, and the final opacity
    /// including [Self::strength]. Skip drawing at zero opacity.
    pub fn lens(&self, center: Vec2, size: Vec2, scale: f32, opacity: f32) -> Glass {
        let opacity = opacity.clamp(0., 1.);
        let speed = (self.row.velocity / 12.).clamp(-1., 1.);
        let reveal = self.strength();
        let growth = Vec2::new(0.83 + 0.17 * reveal, 0.52 + 0.48 * reveal);
        let unit = size.y / 54.;
        let stretch = Vec2::new(-(15. * unit).min(size.x * 0.25), 21. * unit);
        let rect = Rect::centered(center, (size + stretch * speed.abs()) * growth * scale);
        let corner = (25. * unit * scale).min(rect.height * 0.5);
        let mut m = Material::clear();
        m.shadow.opacity = 0.16 * opacity;
        m.shadow.offset_y = 2.;
        m.shadow.blur = 7.;
        m.depth = 16. * unit * scale * opacity;
        m.refraction = 0.76 * opacity;
        m.specular = 0.58 * opacity;
        m.dispersion = 0.24 * opacity;
        m.tint = Some(Color::hex(0x99efff).with_alpha(0.074 * opacity));
        Glass::new(rect)
            .overlay(opacity)
            .shape(Shape::Rounded(corner))
            .flow(Vec2::Y * (0.048 * speed))
            .material(m)
    }
}

/// A vertical list of equally spaced choices. Place the menu inside a panel
/// and give it the bounds of the rows, excluding a title and padding.
/// Pointer movement and focused steps preview a row. A click on a single row
/// or focused activation commits it. The selected label remains highlighted
/// after the lens fades. An empty list draws nothing and ignores input.
///
/// ```
/// use glass_lab::{controls::{Event, GlassMenu}, optics::Rect};
/// let mut menu = GlassMenu::new(&["Aurora", "Sunset", "Grid"], 0);
/// let rows = Rect::new(0., 0., 280., 162.);
/// menu.interact(rows, Event::Focus(true));
/// assert_eq!(menu.interact(rows, Event::Step(1)), None);
/// assert_eq!((menu.value(), menu.preview()), (0, 1));
/// assert_eq!(menu.interact(rows, Event::Activate), Some(1));
/// ```
#[derive(Clone, Copy, Debug)]
pub struct GlassMenu<'a> {
    labels: &'a [&'a str],
    selected: usize,
    cursor: Option<usize>,
    down: Option<usize>,
    input: Interaction,
    marker: MenuMarker,
    #[cfg(feature = "drawing")]
    accent: u32,
}

impl<'a> GlassMenu<'a> {
    pub(crate) fn choices(&self) -> &[&str] {
        self.labels
    }
    pub(crate) fn restyle(&mut self, next: Self) {
        self.labels = next.labels;
        #[cfg(feature = "drawing")]
        {
            self.accent = next.accent;
        }
    }

    control_input!();

    /// Borrow the row labels and select the nearest valid index.
    pub fn new(labels: &'a [&'a str], selected: usize) -> Self {
        Self {
            labels,
            selected: selected.min(labels.len().saturating_sub(1)),
            cursor: None,
            down: None,
            input: Interaction::default(),
            marker: MenuMarker::default(),
            #[cfg(feature = "drawing")]
            accent: 0x99ffed,
        }
    }

    /// Set the sRGB color (0xRRGGBB) of the selected label and checkmark.
    #[cfg(feature = "drawing")]
    pub fn accent(mut self, rgb: u32) -> Self {
        self.accent = rgb;
        self
    }

    /// Last committed row, or zero for an empty list.
    pub fn value(&self) -> usize {
        self.selected
    }

    /// Row under navigation, falling back to the applied selection.
    pub fn preview(&self) -> usize {
        self.cursor.unwrap_or(self.selected)
    }

    /// Synchronize from the host without emitting an action.
    pub fn set_value(&mut self, value: usize) {
        self.interact(Rect::new(0., 0., 0., 0.), Event::Cancel);
        self.selected = value.min(self.labels.len().saturating_sub(1));
    }

    /// Current lens motion for a custom row treatment.
    pub fn marker(&self) -> &MenuMarker {
        &self.marker
    }

    /// Consecutive rows share a boundary, so traversing the visual gap
    /// does not dismiss the marker.
    pub fn row_at(&self, bounds: Rect, p: Vec2) -> Option<usize> {
        let local = p - Vec2::new(bounds.x, bounds.y);
        if self.labels.is_empty()
            || !(0. ..bounds.width).contains(&local.x)
            || !(0. ..bounds.height).contains(&local.y)
        {
            return None;
        }
        let count = self.labels.len();
        let row = (local.y / bounds.height * count as f32) as usize;
        Some(row.min(count - 1))
    }

    /// Navigation wraps at the ends. Cancel and focus loss discard any
    /// preview, even if the pointer was never pressed.
    pub fn interact(&mut self, bounds: Rect, event: Event) -> Option<usize> {
        if self.labels.is_empty() || !self.enabled() {
            return None;
        }
        let row = event.position().and_then(|p| self.row_at(bounds, p));
        let gesture = self.input.route(event, row.is_some());
        let old = self.selected;
        if event.position().is_some() {
            self.cursor = row;
        }
        match gesture {
            Gesture::Press(_) => self.down = row,
            Gesture::Release(_) => {
                if let Some(i) = self.down.take()
                    && Some(i) == row
                {
                    self.selected = i;
                }
            }
            Gesture::Step(n) => {
                let index =
                    (self.preview() as i64 + i64::from(n)).rem_euclid(self.labels.len() as i64);
                self.cursor = Some(index as usize);
            }
            Gesture::Activate => self.selected = self.preview(),
            Gesture::Cancel => {
                self.cursor = None;
                self.down = None;
            }
            Gesture::None => match event {
                Event::Cancel | Event::Focus(false) => self.cursor = None,
                Event::Focus(true) if self.cursor.is_none() => self.cursor = Some(self.selected),
                _ => {}
            },
            Gesture::Drag(_) => {}
        }
        self.marker.target(self.cursor);
        if self.reduced_motion() {
            self.settle();
        }
        (self.selected != old).then_some(self.selected)
    }

    fn settle(&mut self) {
        self.marker.settle();
    }

    /// Advance the transient marker in seconds, stopping once at rest.
    pub fn step(&mut self, dt: f32) -> bool {
        self.marker.step(dt)
    }
}

#[cfg(feature = "drawing")]
impl Paint for GlassMenu<'_> {
    // The marker is the focus indication for individual rows.
    fn lens(&self, bounds: Rect) -> Option<Glass> {
        let opacity = self.marker.strength();
        if self.labels.is_empty() || opacity <= 0.002 {
            return None;
        }
        let pitch = bounds.height / self.labels.len() as f32;
        let y = self
            .marker
            .position()
            .clamp(-0.09, self.labels.len() as f32 - 0.91);
        let center = Vec2::new(bounds.center().x, bounds.y + (y + 0.5) * pitch);
        Some(self.marker.lens(
            center,
            Vec2::new(bounds.width, pitch * (54. / 63.)),
            1.,
            opacity,
        ))
    }

    fn paint_front(&self, c: &mut Canvas, bounds: Rect) {
        if self.labels.is_empty() {
            return;
        }
        let pitch = bounds.height / self.labels.len() as f32;
        let unit = (pitch / 63.).min(bounds.width / 80.).min(1.25);
        let opacity = if self.enabled() { 1. } else { 0.42 };
        for (i, label) in self.labels.iter().enumerate() {
            let y = bounds.y + (i as f32 + 0.5) * pitch;
            let selected = self.selected == i;
            let color = Ink(if selected { self.accent } else { 0xffffff }, opacity);
            c.text(
                label,
                [bounds.x + 22. * unit, y],
                18. * unit,
                color,
                selected,
                0.,
            );
            if selected {
                let x = bounds.x + bounds.width - 26. * unit;
                let joint = [x - 2. * unit, y + 5. * unit];
                c.line([x - 8. * unit, y - unit], joint, 2.6 * unit, color);
                c.line(joint, [x + 8. * unit, y - 6. * unit], 2.6 * unit, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const R: Rect = Rect::new(32., 16., 256., 180.);
    const FIRST: Vec2 = Vec2::new(88., 46.);
    const LAST: Vec2 = Vec2::new(88., 166.);

    fn choices() -> GlassMenu<'static> {
        GlassMenu::new(&["Aurora", "Sunset", "Grid"], 0)
    }

    #[test]
    fn navigation_previews_wrap_and_commit_once() {
        let mut m = choices();
        m.interact(R, Event::Focus(true));
        assert_eq!(m.interact(R, Event::Step(-1)), None);
        assert_eq!((m.value(), m.preview()), (0, 2));
        assert_eq!(m.interact(R, Event::Activate), Some(2));
        assert_eq!(m.interact(R, Event::Activate), None);
        m.interact(R, Event::Step(1));
        assert_eq!(m.preview(), 0);
        m.interact(R, Event::Cancel);
        assert_eq!(m.preview(), 2);
        assert!(!m.marker().shown());
        m.interact(R, Event::Step(2));
        assert_eq!(m.preview(), 1);
        m.interact(R, Event::Focus(false));
        assert_eq!(m.preview(), 2);
        assert_eq!(m.interact(R, Event::Activate), None);
    }

    #[test]
    fn clicks_require_the_same_row_and_survive_neither_cancel_nor_disable() {
        let mut m = choices();
        m.interact(R, Event::Press(FIRST));
        assert_eq!(m.interact(R, Event::Release(LAST)), None);
        for event in [Event::Cancel, Event::Focus(false), Event::Move(Vec2::NAN)] {
            m.interact(R, Event::Press(LAST));
            m.interact(R, event);
            assert_eq!(m.interact(R, Event::Release(LAST)), None);
        }
        m.interact(R, Event::Press(LAST));
        m.set_enabled(false);
        assert!(!m.marker().shown());
        m.set_enabled(true);
        assert_eq!(m.interact(R, Event::Release(LAST)), None);
        m.interact(R, Event::Press(LAST));
        assert_eq!(m.interact(R, Event::Release(LAST)), Some(2));
        assert_eq!(m.interact(R, Event::Release(LAST)), None);
    }

    #[test]
    fn marker_recedes_in_place_and_reduced_motion_preserves_selection() {
        let mut m = choices();
        m.interact(R, Event::Move(LAST));
        m.step(0.06);
        let visible = m.marker().strength();
        assert!(visible > 0.);
        m.interact(R, Event::Move(Vec2::ZERO));
        m.step(0.06);
        assert!(m.marker().strength() < visible);
        assert_eq!(m.marker().position(), 2.);
        m.set_reduced_motion(true);
        assert_eq!(m.marker().strength(), 0.);
        m.interact(R, Event::Move(R.center()));
        assert_eq!(m.marker().position(), 1.);
        assert_eq!(m.marker().strength(), 1.);
        assert_eq!((m.value(), m.preview()), (0, 1));
        assert!(!m.step(1. / 60.));
        #[cfg(feature = "drawing")]
        assert_eq!(m.lens(R).unwrap().rect.center(), R.center());
    }

    #[test]
    fn row_intervals_have_no_gaps_and_empty_lists_ignore_events() {
        let m = choices();
        assert_eq!(m.row_at(R, Vec2::new(32., 16.)), Some(0));
        assert_eq!(m.row_at(R, Vec2::new(32., 76.)), Some(1));
        assert_eq!(m.row_at(R, Vec2::new(32., 196.)), None);
        let mut empty = GlassMenu::new(&[], 3);
        for event in [
            Event::Focus(true),
            Event::Step(1),
            Event::Activate,
            Event::Move(LAST),
        ] {
            assert_eq!(empty.interact(R, event), None);
        }
        assert!(!empty.marker().shown());
        assert_eq!(empty.value(), 0);
    }
}

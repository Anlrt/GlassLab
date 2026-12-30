use super::{Event, Gesture, Interaction};
use crate::{
    fluid::{Deformation, Droplet, MotionProfile, substeps},
    optics::{Animated, Color, Glass, GlassRole, Material, Rect, Spring, Vec2},
};
use std::ops::RangeInclusive;
#[cfg(feature = "drawing")]
use {
    super::Paint,
    crate::view::{Canvas, Ink},
};

/// A compact slider drawn with ordinary vector ink, without an optical pass.
pub type Slider = SliderControl<false>;
/// A transparent lens over a thick track. The fill is refracted by the lens.
pub type GlassSlider = SliderControl<true>;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Scale {
    min: f32,
    max: f32,
    increment: Option<f32>,
}

impl Scale {
    // Arithmetic in f64 also covers a range whose span would overflow f32.
    fn span(self) -> f64 {
        f64::from(self.max) - f64::from(self.min)
    }

    fn fraction(self, value: f32) -> f32 {
        ((f64::from(value) - f64::from(self.min)) / self.span()) as f32
    }

    // Decimal steps like 0.01_f32 are slightly short. Align a nominally
    // integral number of steps to the endpoint, even if the maximum is zero
    // where simply narrowing the last tick to f32 would not hide the error.
    fn end_tolerance(self, step: f64) -> f64 {
        (self.span() * f64::from(f32::EPSILON)).min(0.25 * step)
    }

    fn at_offset(self, offset: f64) -> f32 {
        if offset <= 0. {
            return self.min;
        }
        let span = self.span();
        if offset >= span {
            return self.max;
        }
        let mut snapped = offset;
        if let Some(step) = self.increment {
            let step = f64::from(step);
            snapped = (offset / step).round() * step;
            // The final interval may be shorter than a full step.
            if span - snapped <= self.end_tolerance(step)
                || (snapped - offset).abs() >= span - offset
            {
                return self.max;
            }
        }
        (f64::from(self.min) + snapped) as f32
    }

    fn bounded(self, value: f32) -> f32 {
        self.at_offset(f64::from(value) - f64::from(self.min))
    }

    fn adjust(self, value: f32, steps: i32) -> f32 {
        if steps == 0 {
            return value;
        }
        let span = self.span();
        let offset = f64::from(value) - f64::from(self.min);
        let n = f64::from(steps);
        let Some(step) = self.increment.map(f64::from) else {
            return self.at_offset(offset + n * span * 0.05);
        };
        let mut index = (offset / step).round();
        if value == self.max {
            index = ((span - self.end_tolerance(step)) / step).ceil();
        }
        self.at_offset((index + n) * step)
    }
}

fn droplet<const GLASS: bool>() -> Droplet {
    let mut drop = Droplet::default();
    if GLASS {
        drop.set_profile(MotionProfile {
            inertia: 1.35,
            damping: 0.93,
            press: 1.85,
        });
    }
    drop
}

#[derive(Default, Clone)]
struct Grip {
    x: f32,
    travel: f32,
    fraction: f32,
}

/// Shared state for [Slider] and [GlassSlider]. Bounds cover the whole
/// horizontal control, in local points. Their height is the default handle
/// height. During a drag, [Self::preview] changes while [Self::value] remains
/// committed. A release emits the changed value at most once.
#[derive(Clone)]
pub struct SliderControl<const GLASS: bool> {
    input: Interaction,
    scale: Scale,
    // Keep the original constructor value until the range has been supplied.
    source: f32,
    preview: f32,
    position: Animated,
    drop: Droplet,
    drag: Grip,
    thumb_size: Option<Vec2>,
    direct: bool,
    track_height: Option<f32>,
    material: Material,
    custom_material: bool,
    interactive: bool,
    pulse: f32,
    accent: u32,
}

impl<const GLASS: bool> SliderControl<GLASS> {
    pub(crate) fn same_range(&self, next: &Self) -> bool {
        self.scale == next.scale
    }
    pub(crate) fn restyle(&mut self, next: Self) {
        self.scale = next.scale;
        self.thumb_size = next.thumb_size;
        self.direct = next.direct;
        self.track_height = next.track_height;
        self.material = next.material;
        self.custom_material = next.custom_material;
        self.interactive = next.interactive;
        if !self.interactive {
            self.pulse = 0.;
        }
        self.accent = next.accent;
    }

    control_input!();

    /// Continuous by default, with a 0..=1 range and 5% navigation steps.
    pub fn new(value: f32) -> Self {
        let source = if value.is_finite() { value } else { 0. };
        let preview = source.clamp(0., 1.);
        let mut material = Material::clear();
        material.depth = 22.;
        material.specular = 0.62;
        material.dispersion = 0.48;
        material.shadow.blur = 6.;
        material.shadow.offset_y = 3.;
        material.shadow.opacity = 0.28;
        Self {
            input: Interaction::default(),
            scale: Scale {
                min: 0.,
                max: 1.,
                increment: None,
            },
            source,
            preview,
            position: Animated::new(preview, Spring::INTERACTIVE),
            drop: droplet::<GLASS>(),
            drag: Grip::default(),
            thumb_size: None,
            direct: false,
            track_height: None,
            material,
            custom_material: false,
            interactive: false,
            pulse: 0.,
            accent: 0x99ffed,
        }
    }

    /// Set finite, increasing bounds. Invalid ranges leave the scale unchanged.
    pub fn range(mut self, range: RangeInclusive<f32>) -> Self {
        let (min, max) = range.into_inner();
        if min.is_finite() && max.is_finite() && max > min {
            self.scale.min = min;
            self.scale.max = max;
            self.snap(self.source);
        }
        self
    }

    /// Quantize relative to the minimum. Both ends are always selectable.
    /// Non-positive or non-finite increments restore continuous dragging.
    pub fn increment(mut self, increment: f32) -> Self {
        self.scale.increment = (increment.is_finite() && increment > 0.).then_some(increment);
        self.snap(self.source);
        self
    }

    /// Fill color, encoded as 0xRRGGBB.
    pub fn accent(mut self, rgb: u32) -> Self {
        self.set_accent(rgb);
        self
    }

    /// Change the fill without resetting an active interaction.
    pub fn set_accent(&mut self, rgb: u32) {
        self.accent = rgb;
    }

    /// Override the handle's resting size in logical points.
    pub fn thumb_size(mut self, size: Vec2) -> Self {
        self.thumb_size = (size.is_finite() && size.min_element() > 0.).then_some(size);
        self
    }

    /// Override the track thickness in logical points.
    pub fn track_height(mut self, height: f32) -> Self {
        self.track_height = (height.is_finite() && height > 0.).then_some(height);
        self
    }

    /// Last committed value, including any external updates.
    pub fn value(&self) -> f32 {
        self.scale.bounded(self.source)
    }

    /// Current uncommitted value while dragging, otherwise [Self::value].
    pub fn preview(&self) -> f32 {
        self.preview
    }

    /// Animated position on the rail, normalized to 0..=1.
    pub fn fraction(&self) -> f32 {
        if self.direct {
            self.scale.fraction(self.preview)
        } else {
            self.position.value.clamp(0., 1.)
        }
    }

    /// Signed speed as a fraction of rail length per second.
    pub fn velocity(&self) -> f32 {
        self.position.velocity
    }

    /// Current surface response before placement and clipping.
    pub fn deformation(&self) -> Deformation {
        let mut pose = self.drop.sample();
        if GLASS && self.interactive {
            let lift = Self::lift(pose.scale);
            // Return to exactly the flat silhouette before switching to ink.
            pose.strain *= lift;
            pose.flow *= lift;
            pose.scale *= 1. + 0.12 * lift;
        }
        pose
    }

    // The existing pressure spring expands the reference drop by about
    // 10.5% under load. Ignore its tiny second rebound when choosing the
    // optical pass. The size still follows the complete damped motion.
    fn lift(scale: f32) -> f32 {
        let t = ((scale - 1.002) / 0.098).clamp(0., 1.);
        t * t * (3. - 2. * t)
    }

    #[cfg(any(test, feature = "drawing"))]
    fn glass_visible(&self) -> bool {
        GLASS && (!self.interactive || Self::lift(self.drop.sample().scale) > 0.)
    }

    /// Animate an external change without generating an input notification.
    pub fn set_value(&mut self, value: f32) {
        if !value.is_finite() {
            return;
        }
        if self.pressed() {
            self.input.route(Event::Cancel, false);
        }
        self.pulse = 0.;
        self.source = value;
        self.target(self.value(), Spring::INTERACTIVE);
    }

    /// Apply a value immediately and clear all residual motion.
    pub fn snap(&mut self, value: f32) {
        if value.is_finite() {
            self.set_value(value);
            self.settle();
        }
    }

    fn target(&mut self, value: f32, spring: Spring) {
        self.preview = value;
        if self.input.reduced_motion() {
            self.settle();
        } else {
            self.position.animate_to(self.scale.fraction(value), spring);
        }
    }

    fn settle(&mut self) {
        self.pulse = 0.;
        self.position.snap(self.scale.fraction(self.preview));
        self.drop = droplet::<GLASS>();
    }
}

impl GlassSlider {
    /// Use a solid handle at rest and engage the lens during a drag, tap
    /// or keyboard/controller adjustment. The resting diameter defaults to
    /// 84% of the control height. Reduced motion keeps the solid handle.
    /// Use [Self::material] in either order to override [Material::lens].
    pub fn interactive(mut self) -> Self {
        self.interactive = true;
        if !self.custom_material {
            self.material = Material::lens();
        }
        self
    }

    /// Replace the handle's optical material.
    pub fn material(mut self, material: Material) -> Self {
        self.material = material;
        self.custom_material = true;
        self
    }
}

impl Slider {
    /// Keep the fill and thumb aligned with the live value in a parameter
    /// editor. Deformation still responds to velocity and focus.
    pub fn direct(mut self, enabled: bool) -> Self {
        self.direct = enabled;
        self
    }

    /// Use the actual handle size and horizontal travel in logical points
    /// for the motion response. Call instead of [Self::step] when adjacent
    /// sliders have different lengths or the panel can be resized.
    pub fn step_in(&mut self, bounds: Rect, dt: f32) -> bool {
        if bounds.width <= 0. || bounds.height <= 0. || !bounds.center().is_finite() {
            return self.step(dt);
        }
        let size = self.size(bounds);
        self.advance(dt, size, (bounds.width - size.x).max(0.))
    }

    /// Fade in the rail and grow the handle from the fill boundary.
    /// The control's value and hit bounds remain unchanged.
    #[cfg(feature = "drawing")]
    pub fn paint_reveal(&self, c: &mut Canvas, bounds: Rect, reveal: f32) {
        if reveal.is_finite() && reveal > 0. {
            self.paint_slider(c, bounds, reveal.min(1.));
        }
    }
}

impl<const GLASS: bool> SliderControl<GLASS> {
    const RESPONSE: Spring = if GLASS {
        Spring::new(0.15, 0.08)
    } else {
        Spring::INTERACTIVE
    };

    fn size(&self, bounds: Rect) -> Vec2 {
        let aspect = if GLASS { 1. } else { 36. / 23. };
        let height = bounds.height * if GLASS && self.interactive { 0.84 } else { 1. };
        let size = self
            .thumb_size
            .unwrap_or(Vec2::new(height * aspect, height));
        size * (bounds.width.max(0.) / size.x).min(1.)
    }

    /// The position of a flat handle. Filled length is always measured from
    /// the beginning of the rail, independently of the size of the handle.
    pub fn thumb_rect(rail: Rect, size: Vec2, value: f32) -> Rect {
        let width = size.x.min(rail.width).max(0.);
        Rect::new(
            rail.x + (rail.width - width) * value.clamp(0., 1.),
            rail.center().y - size.y * 0.5,
            width,
            size.y,
        )
    }

    /// Freeze the press offset and travel for a custom vector slider. Returns
    /// ((origin, travel), fraction). Track presses start at the pointer.
    pub fn grab(rail: Rect, thumb: Rect, value: f32, p: Vec2) -> (Vec2, f32) {
        let travel = rail.width - thumb.width;
        if travel > 0. && Glass::new(thumb).contains(p) {
            (Vec2::new(p.x - value * travel, travel), value)
        } else {
            let width = rail.width.max(f32::EPSILON);
            (
                Vec2::new(rail.x, width),
                ((p.x - rail.x) / width).clamp(0., 1.),
            )
        }
    }

    /// Current animated shape in the same coordinates used by [Self::interact].
    pub fn thumb(&self, bounds: Rect) -> Glass {
        if !(bounds.width > 0. && bounds.height > 0. && bounds.center().is_finite()) {
            return Glass::new(Rect::new(0., 0., 0., 0.));
        }
        let size = self.size(bounds);
        let pose = self.deformation();
        if !GLASS {
            let stretch = (1. + 2. * pose.strain.x).clamp(0.9, 1.2);
            let size = size * Vec2::new(stretch, stretch.recip()) * pose.scale;
            return Glass::new(Self::thumb_rect(bounds, size, self.fraction()))
                .role(GlassRole::Handle);
        }
        let origin = Vec2::new(0., bounds.center().y);
        let mut material = self.material;
        if self.interactive {
            let lift = Self::lift(self.drop.sample().scale);
            if lift < 1. {
                // Interpolate a single surface from the resting ink colour.
                // Stacking a translucent solid over the lens doubles its rim.
                let mut solid = material.tinted(Color::hex(0xf8fcff));
                solid.shadow.opacity = 0.;
                solid.specular = 0.;
                material = solid.mix(material, lift);
            }
        }
        let mut lens = pose.apply(Glass::new(Rect::centered(origin, size)).material(material));
        // Align the actual deformed edges, including shear of the middle chord.
        let side = Vec2::X * (lens.rect.width * 0.5);
        let left = lens.world_offset(-side).x;
        let width = lens.world_offset(side).x - left;
        let ratio = (bounds.width / width).clamp(0., 1.);
        if ratio < 1. {
            lens.rect =
                Rect::centered(origin, Vec2::new(lens.rect.width, lens.rect.height) * ratio);
        }
        lens.rect.x += bounds.x + (bounds.width - width * ratio) * self.fraction() - left * ratio;
        lens.role(GlassRole::Handle)
    }

    /// Hit area includes the expanded thumb, even outside the original bounds.
    pub fn contains(&self, bounds: Rect, p: Vec2) -> bool {
        bounds.width > 0.
            && bounds.height > 0.
            && bounds.center().is_finite()
            && ((p.x >= bounds.x
                && p.x <= bounds.x + bounds.width
                && p.y >= bounds.y
                && p.y <= bounds.y + bounds.height)
                || self.thumb(bounds).contains(p))
    }

    fn seek(&mut self, p: Vec2) {
        let fraction = (self.drag.fraction + (p.x - self.drag.x) / self.drag.travel).clamp(0., 1.);
        // A click without displacement must not quantize the f32 round-trip
        // through a rendered fraction into a spurious change.
        let value = if fraction == self.scale.fraction(self.value()) {
            self.value()
        } else {
            self.scale
                .at_offset(f64::from(fraction) * self.scale.span())
        };
        self.target(value, Self::RESPONSE);
    }

    fn commit(&mut self) -> Option<f32> {
        if self.value() == self.preview {
            return None;
        }
        self.source = self.preview;
        Some(self.preview)
    }

    /// Feed input in the same local coordinates as drawing. Deliver pointer
    /// movement and release to the pressed control even outside its bounds.
    pub fn interact(&mut self, bounds: Rect, event: Event) -> Option<f32> {
        let hit = event.position().is_some_and(|p| self.contains(bounds, p));
        if matches!(event, Event::Cancel | Event::Focus(false)) {
            self.pulse = 0.;
        }
        match self.input.route(event, hit) {
            Gesture::Press(p) => {
                let lens = self.thumb(bounds);
                let side = Vec2::X * (0.5 * lens.rect.width);
                let width = lens.world_offset(side).x - lens.world_offset(-side).x;
                let travel = bounds.width - width;
                let grabbed = lens.contains(p) && travel > f32::EPSILON;
                self.drag = Grip {
                    x: if grabbed { p.x } else { bounds.x },
                    travel: if grabbed {
                        travel
                    } else {
                        bounds.width.max(f32::EPSILON)
                    },
                    fraction: if grabbed { self.fraction() } else { 0. },
                };
                if GLASS {
                    if self.interactive && !self.reduced_motion() {
                        // Keep fast clicks visible across a frame boundary.
                        self.pulse = 0.045;
                    }
                    let delta = if grabbed {
                        p.x - lens.rect.center().x
                    } else {
                        0.
                    };
                    self.drop
                        .set_grip(Vec2::X * (2. * delta / self.size(bounds).x));
                }
                self.seek(p);
            }
            Gesture::Drag(p) => self.seek(p),
            Gesture::Release(p) => {
                self.seek(p);
                return self.commit();
            }
            Gesture::Step(n) => {
                self.target(self.scale.adjust(self.value(), n), Self::RESPONSE);
                if GLASS
                    && self.interactive
                    && self.preview != self.value()
                    && !self.reduced_motion()
                {
                    self.drop.set_grip(Vec2::ZERO);
                    self.pulse = 0.09;
                }
                return self.commit();
            }
            Gesture::Cancel => {
                self.pulse = 0.;
                self.target(self.value(), Spring::INTERACTIVE);
            }
            Gesture::Activate | Gesture::None => {}
        }
        None
    }

    /// Advance in seconds. Static controls stop requesting redraws.
    pub fn step(&mut self, dt: f32) -> bool {
        // Reference dimensions keep physical response independent of host DPI.
        if GLASS {
            self.advance(dt, Vec2::splat(76.), 424.)
        } else {
            self.advance(dt, self.thumb_size.unwrap_or(Vec2::new(36., 23.)), 400.)
        }
    }

    fn advance(&mut self, dt: f32, size: Vec2, span: f32) -> bool {
        if self.input.reduced_motion() {
            return false;
        }
        if !dt.is_finite() || dt <= 0. {
            return self.pressed()
                || self.pulse > 0.
                || self.position.step(0.)
                || self.drop.sample() != Deformation::default();
        }
        let pressure = (self.pressed() || (self.direct && self.focused())) as u8 as f32;
        if self.position.settled() && self.pulse <= 0. {
            return self.drop.step(dt, size, Vec2::ZERO, pressure);
        }
        let mut moving = false;
        for h in substeps(dt) {
            moving = self.position.step(h);
            let speed = Vec2::X * self.position.velocity * span;
            if self.pulse > 0. {
                // Split once at the end of the pulse, even on a long frame.
                let held = h.min(self.pulse);
                self.pulse -= held;
                moving |= self.drop.step(held, size, speed, 1.);
                if h > held {
                    moving |= self.drop.step(h - held, size, speed, pressure);
                }
                moving |= self.pulse > 0.;
            } else {
                moving |= self.drop.step(h, size, speed, pressure);
            }
            if !moving {
                break;
            }
        }
        moving
    }
}

#[cfg(feature = "drawing")]
impl<const GLASS: bool> SliderControl<GLASS> {
    fn paint_slider(&self, c: &mut Canvas, bounds: Rect, reveal: f32) {
        let base = self.size(bounds).y;
        let height = self
            .track_height
            .unwrap_or(base * if GLASS { 0.75 } else { 8. / 23. })
            .min(bounds.width)
            .min(bounds.height);
        let track = Rect::new(
            bounds.x,
            bounds.center().y - 0.5 * height,
            bounds.width,
            height,
        );
        let appearance = c.appearance();
        let background = if appearance.increase_contrast {
            Ink(0x637791, reveal)
        } else if appearance.reduce_transparency {
            Ink(0x485e7c, reveal)
        } else if GLASS {
            Ink(0x030917, 0.52)
        } else {
            Ink(0xbfd9f8, 0.22 * reveal)
        };
        c.fill(track, height * 0.5, background);
        let width = track.width * self.fraction();
        if width > 0. {
            // The broad optical rail must not leak past its rounded end.
            let h = if GLASS { height.min(width) } else { height };
            c.fill(
                Rect::new(track.x, track.center().y - h * 0.5, width, h),
                height.min(width) * 0.5,
                Ink(self.accent, reveal * if self.enabled() { 1. } else { 0.35 }),
            );
        }
        if !self.glass_visible() {
            let mut r = self.thumb(bounds).rect;
            if reveal < 1. {
                r = Self::thumb_rect(
                    bounds,
                    Vec2::new(r.width, r.height) * reveal,
                    self.fraction(),
                );
            }
            let opacity = reveal * if self.enabled() { 1. } else { 0.45 };
            c.fill(r, r.height * 0.5, Ink(0xf8fcff, opacity));
            if appearance.increase_contrast {
                c.outline(
                    r,
                    r.height * 0.5,
                    2.0_f32.min(r.height * 0.15),
                    Ink(0x061b2b, opacity),
                );
            }
        }
    }
}

#[cfg(feature = "drawing")]
impl<const GLASS: bool> Paint for SliderControl<GLASS> {
    fn focused(&self) -> bool {
        self.input.focused()
    }

    fn paint_base(&self, c: &mut Canvas, bounds: Rect) {
        self.paint_slider(c, bounds, 1.);
    }

    fn lens(&self, bounds: Rect) -> Option<Glass> {
        self.glass_visible().then(|| {
            let mut lens = self.thumb(bounds);
            if !self.enabled() {
                lens.material.dim = 0.35;
            }
            lens
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const R: Rect = Rect::new(73., 15., 400., 52.);

    #[test]
    fn interactive_thumb_keeps_its_drag_and_both_endpoints_as_it_lifts() {
        let mut s = GlassSlider::new(0.5).interactive();
        let rest = s.thumb(R);
        assert!(rest.rect.height < R.height && !s.glass_visible());
        s.interact(R, Event::Press(R.center()));
        s.step(0.02);
        let changing = s.thumb(R);
        let alpha = changing.material.tint.unwrap().alpha;
        assert!(s.glass_visible() && alpha > 0. && alpha < 1.);
        s.step(0.4);
        let held = s.thumb(R);
        assert_eq!(held.role, GlassRole::Handle);
        assert!(held.rect.height > R.height && held.material.tint.is_none());
        assert!(s.contains(R, Vec2::new(R.center().x, R.y - 0.25)));
        s.interact(R, Event::Move(R.center()));
        assert_eq!(s.preview(), 0.5);
        for side in [-1., 1.] {
            s.interact(R, Event::Move(R.center() + Vec2::X * (side * R.width)));
            s.step(0.4);
            let g = s.thumb(R);
            let edge = g.rect.center() + g.world_offset(Vec2::X * (side * g.rect.width * 0.5));
            assert!((edge.x - R.center().x - side * R.width * 0.5).abs() < 0.002);
        }
        assert_eq!(s.value(), 0.5);
        assert_eq!(
            s.interact(R, Event::Release(R.center() + Vec2::X * R.width)),
            Some(1.)
        );
        for _ in 0..45 {
            s.step(1. / 60.);
        }
        assert!(!s.glass_visible() && !s.step(0.01));
        assert_eq!(s.thumb(R).rect.height, rest.rect.height);
    }

    #[test]
    fn interactive_steps_retarget_without_a_jump_and_reduce_to_ink() {
        let custom = Material::regular();
        let mut s = GlassSlider::new(0.5)
            .material(custom)
            .interactive()
            .increment(0.25);
        s.interact(R, Event::Focus(true));
        assert_eq!(s.interact(R, Event::Step(1)), Some(0.75));
        s.step(0.07);
        assert!(s.glass_visible());
        let moving = s.thumb(R);
        assert_eq!(moving.material.depth, custom.depth);
        s.restyle(
            GlassSlider::new(0.75)
                .interactive()
                .material(custom)
                .increment(0.25),
        );
        assert_eq!(s.interact(R, Event::Step(-1)), Some(0.5));
        assert_eq!(s.thumb(R).rect, moving.rect);
        s.set_reduced_motion(true);
        assert!(!s.glass_visible() && !s.step(0.1));
        assert_eq!(s.fraction(), 0.5);
        assert_eq!(s.interact(R, Event::Step(-1)), Some(0.25));
        assert!(!s.glass_visible() && !s.step(0.1));
        s.set_reduced_motion(false);
        s.interact(R, Event::Press(R.center()));
        s.interact(R, Event::Focus(false));
        s.step(0.04);
        assert!(!s.glass_visible() && !s.pressed());
        assert_eq!(s.preview(), 0.25);
    }

    #[cfg(feature = "drawing")]
    #[test]
    fn interactive_tap_adds_an_optical_pass_only_while_visible() {
        let passes = |s: &GlassSlider| {
            let mut scene = crate::view::Composition::new((600, 160), 1.);
            s.draw(&mut scene.root(), R);
            scene.pass_count()
        };
        let mut s = GlassSlider::new(0.5);
        assert_eq!(passes(&s), 2);
        s = s.interactive();
        assert_eq!(passes(&s), 1);
        s.interact(R, Event::Press(R.center()));
        s.interact(R, Event::Release(R.center()));
        s.step(0.04);
        assert_eq!(passes(&s), 2);
        s.step(0.4);
        assert_eq!(passes(&s), 1);
    }

    #[test]
    fn both_build_orders_preserve_the_value_and_reach_the_short_final_step() {
        for mut s in [
            Slider::new(8.).range(-2.0..=8.0).increment(3.),
            Slider::new(8.).increment(3.).range(-2.0..=8.0),
        ] {
            assert_eq!(s.value(), 8.);
            assert_eq!(s.interact(R, Event::Step(-1)), None);
            s.interact(R, Event::Focus(true));
            for (n, expected) in [(-1, 7.), (-3, -2.), (3, 7.), (1, 8.)] {
                assert_eq!(s.interact(R, Event::Step(n)), Some(expected));
            }
            assert_eq!(s.interact(R, Event::Step(1)), None);
            s.set_value(7.6);
            assert_eq!(s.value(), 8.);
            s.set_value(7.4);
            assert_eq!(s.value(), 7.);
            assert_eq!(s.interact(R, Event::Step(i32::MIN)), Some(-2.));
            assert_eq!(s.interact(R, Event::Step(i32::MAX)), Some(8.));
        }
    }

    #[test]
    fn repeated_decimal_steps_do_not_stall_near_an_endpoint() {
        let mut s = GlassSlider::new(1.).increment(0.01);
        s.interact(R, Event::Focus(true));
        for n in (0..100).rev() {
            let v = s.interact(R, Event::Step(-1)).unwrap();
            assert!((v - n as f32 * 0.01).abs() < 1e-6);
        }
        assert_eq!(s.interact(R, Event::Step(-1)), None);
        for _ in 0..100 {
            assert!(s.interact(R, Event::Step(1)).is_some());
        }
        assert_eq!(s.value(), 1.);
        let mut gain = Slider::new(0.).range(-1.0..=0.0).increment(0.01);
        gain.interact(R, Event::Focus(true));
        let below_zero = gain.interact(R, Event::Step(-1)).unwrap();
        assert!((below_zero + 0.01).abs() < 1e-6);
        assert_eq!(gain.interact(R, Event::Step(1)), Some(0.));
        assert_eq!(gain.interact(R, Event::Step(1)), None);
    }

    #[test]
    fn translated_drag_previews_then_commits_the_final_pointer_position_once() {
        let mut s = GlassSlider::new(0.5).increment(0.25);
        let offset = Vec2::new(312., -27.);
        let at = offset + R.center() + Vec2::X * 18.;
        s.interact(R, Event::Press(at).local(offset));
        assert!(s.pressed());
        let delta = Vec2::X * (R.width - R.height) * 0.3;
        assert_eq!(s.interact(R, Event::Move(at + delta).local(offset)), None);
        assert_eq!(s.preview(), 0.75);
        assert_eq!(s.value(), 0.5);
        let release = Event::Release(at + delta * 4.).local(offset);
        assert_eq!(s.interact(R, release), Some(1.));
        assert_eq!(s.interact(R, release), None);
        assert!(!s.pressed());
        assert_eq!(s.value(), 1.);
    }

    #[test]
    fn stationary_press_does_not_change_the_committed_value() {
        let mut s = GlassSlider::new(-0.01472).range(-1.0..=1.0);
        let value = s.value();
        let p = s.thumb(R).rect.center() + Vec2::X * 18.;
        s.interact(R, Event::Press(p));
        s.step(0.2);
        s.interact(R, Event::Move(p));
        assert_eq!(s.preview(), value);
        assert_eq!(s.interact(R, Event::Release(p)), None);
        assert_eq!(s.value(), value);
    }

    #[test]
    fn interrupted_drag_reverts_and_never_commits_after_capture_loss() {
        let mut s = Slider::new(0.);
        for event in [Event::Cancel, Event::Focus(false), Event::Move(Vec2::NAN)] {
            s.interact(R, Event::Focus(true));
            s.interact(R, Event::Press(R.center()));
            assert_eq!(s.preview(), 0.5);
            assert_eq!(s.interact(R, Event::Step(1)), None);
            assert_eq!(s.interact(R, event), None);
            assert_eq!(s.interact(R, Event::Release(R.center())), None);
            assert_eq!(s.preview(), 0.);
            assert_eq!(s.value(), 0.);
        }
        s.interact(R, Event::Press(R.center()));
        s.set_enabled(false);
        assert_eq!(s.preview(), 0.);
        assert!(!s.pressed());
        s.interact(R, Event::Press(R.center()));
        assert!(!s.pressed());
        s.set_enabled(true);
        assert_eq!(s.interact(R, Event::Release(R.center())), None);
    }

    #[test]
    fn reverse_during_motion_then_reduce_without_losing_the_preview() {
        let mut s = GlassSlider::new(0.);
        s.set_value(1.);
        assert!(s.step(0.));
        assert!(s.step(1. / 60.));
        let before = (s.fraction(), s.velocity());
        s.set_value(0.);
        assert_eq!(before, (s.fraction(), s.velocity()));
        s.interact(R, Event::Press(R.center()));
        s.set_reduced_motion(true);
        assert_eq!(s.fraction(), 0.5);
        assert_eq!(s.velocity(), 0.);
        assert_eq!(s.value(), 0.);
        assert!(!s.step(1. / 60.));
        s.interact(R, Event::Cancel);
        assert_eq!(s.fraction(), 0.);
        assert!(!s.step(1. / 60.));
    }

    #[test]
    fn invalid_inputs_and_collapsed_bounds_do_not_poison_a_healthy_slider() {
        let mut s = Slider::new(0.42).range(3.0..=3.0).increment(f32::NAN);
        let collapsed = Rect::new(0., 0., 0., 0.);
        s.interact(collapsed, Event::Press(Vec2::ZERO));
        assert!(!s.pressed());
        s.set_value(f32::NAN);
        assert!(!s.step(f32::NAN));
        assert_eq!(s.value(), 0.42);
        assert_eq!(s.fraction(), 0.42);
        let mut wide = Slider::new(0.).range(-f32::MAX..=f32::MAX);
        assert_eq!(wide.fraction(), 0.5);
        wide.interact(R, Event::Focus(true));
        assert_eq!(wide.interact(R, Event::Step(30)), Some(f32::MAX));
    }
}

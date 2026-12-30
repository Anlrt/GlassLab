//! A reusable material and optional press response for arbitrary foreground ink.
use super::{Event, Gesture, Interaction};
use crate::{
    Profile,
    optics::{Animated, Glass, GlassRole, Material, Rect, Shape, Spring, Vec2},
};
#[cfg(feature = "drawing")]
use {
    super::Paint,
    crate::view::{Canvas, Group},
};

/// Persistent state for one custom control. Reuse it across frames and build
/// the temporary content painters only when drawing. By default the surface
/// is a capsule. A flat surface keeps its input and content but emits no lens.
///
/// ```
/// use glass_lab::{controls::{Event, Surface}, optics::{Rect, Shape}};
/// let bounds = Rect::new(0., 0., 160., 48.);
/// let mut action = Surface::frosted().shape(Shape::Rounded(16.));
/// action.interact(bounds, Event::Press(bounds.center()));
/// action.set_material(None);
/// assert!(action.lens(bounds).is_none());
/// assert_eq!(action.interact(bounds, Event::Release(bounds.center())), Some(()));
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Surface {
    input: Interaction,
    pressure: Animated,
    material: Option<Material>,
    engaged: Option<Material>,
    pulse: f32,
    shape: Shape,
    inscribed: bool,
    responsive: bool,
}

impl Surface {
    const RELEASE: Spring = Spring::new(0.31, 0.22);

    pub(crate) fn restyle(&mut self, next: Self) {
        self.shape = next.shape;
        self.material = next.material;
        self.engaged = next.engaged;
        self.inscribed = next.inscribed;
        self.responsive = next.responsive;
        if !self.responsive {
            self.settle();
        } else if self.engaged.is_none() && self.pulse > 0. {
            self.pulse = 0.;
            self.pressure.animate_to(0., Self::RELEASE);
        }
    }

    pub(crate) fn hit_shape(&self) -> Shape {
        self.shape
    }

    control_input!();

    pub fn flat() -> Self {
        Self {
            input: Interaction::default(),
            pressure: Animated::new(0., Spring::SNAPPY),
            material: None,
            engaged: None,
            pulse: 0.,
            shape: Shape::Capsule,
            inscribed: false,
            responsive: true,
        }
    }

    pub fn new(material: Material) -> Self {
        Self {
            material: Some(material),
            ..Self::flat()
        }
    }

    pub fn clear() -> Self {
        Self::new(Material::clear())
    }

    pub fn frosted() -> Self {
        Self::new(Profile::matte().material())
    }

    /// Change the appearance without losing capture, focus or motion.
    pub fn set_material(&mut self, material: Option<Material>) {
        self.material = material;
    }

    pub fn material(&self) -> Option<Material> {
        self.material
    }

    /// Lift into a clear lens while pressed. Reserve a margin of 6% of the
    /// short side (up to 3.6 points) around the resting bounds. Capture and
    /// focus retain the original shape. A flat surface still emits no glass.
    ///
    /// ```
    /// use glass_lab::{controls::{Event, Surface}, optics::{Material, Rect}};
    /// let mut key = Surface::new(Material::regular()).interactive();
    /// let r = Rect::new(0., 0., 120., 40.);
    /// key.interact(r, Event::Press(r.center()));
    /// key.step(0.05);
    /// assert!(key.visual_rect(r).height > r.height);
    /// ```
    pub fn interactive(self) -> Self {
        self.interactive_with(Material::lens())
    }

    /// Like [Self::interactive], with an explicit material at full pressure.
    /// The resting and engaged states share one optical surface.
    pub fn interactive_with(mut self, engaged: Material) -> Self {
        self.engaged = Some(engaged);
        self
    }

    #[cfg(feature = "drawing")]
    pub(crate) fn interactive_lens(&self) -> bool {
        self.engaged.is_some()
    }

    pub fn shape(mut self, shape: Shape) -> Self {
        self.shape = shape;
        self.inscribed = false;
        self
    }

    /// Fit a centered circle inside a potentially non-square allocation.
    pub fn circle(mut self) -> Self {
        self.shape = Shape::Capsule;
        self.inscribed = true;
        self
    }

    /// Toggle visual feedback independently of action delivery.
    pub fn responsive(mut self, enabled: bool) -> Self {
        self.responsive = enabled;
        if !enabled {
            self.settle();
        }
        self
    }

    /// The stable region used for input and focus.
    pub fn bounds(&self, allocation: Rect) -> Rect {
        if self.inscribed {
            let diameter = allocation.width.min(allocation.height);
            Rect::centered(allocation.center(), Vec2::splat(diameter))
        } else {
            allocation
        }
    }

    pub fn contains(&self, allocation: Rect, point: Vec2) -> bool {
        let r = self.bounds(allocation);
        r.width > 0.
            && r.height > 0.
            && point.is_finite()
            && Glass::new(r).shape(self.shape).contains(point)
    }

    /// The press spring may briefly overshoot zero as it settles.
    pub fn pressure(&self) -> f32 {
        self.pressure.value
    }

    pub fn visual_rect(&self, allocation: Rect) -> Rect {
        let bounds = self.bounds(allocation);
        if self.pressure.value == 0. {
            return bounds;
        }
        let size = Vec2::new(bounds.width, bounds.height);
        if self.engaged.is_some() {
            let grow = 0.12 * size.min_element().min(60.) * self.pressure.value;
            return Rect::centered(bounds.center(), size + Vec2::splat(grow));
        }
        Rect::centered(bounds.center(), size * (1. - 0.056 * self.pressure.value))
    }

    pub fn lens(&self, allocation: Rect) -> Option<Glass> {
        let mut material = self.material?;
        // The text colour stays the same while a pressed surface lifts
        // into a neutral lens. Keep its original contrast polarity.
        let dark_ink = material.finish.adaptation < 0.;
        let pressure = self.pressure.value;
        if let Some(engaged) = self.engaged {
            if self.reduced_motion() && self.responsive && self.pressed() && self.hovered() {
                material = engaged;
            } else if pressure > 0. {
                material = material.mix(engaged, pressure.min(1.));
            }
        } else {
            material.shadow.offset_y *= 1. - pressure * 0.65;
            material.shadow.opacity *= 1. - pressure * 0.52;
        }
        if !self.enabled() {
            material.dim = material.dim.max(0.55);
            material.specular *= 0.25;
        } else if self.responsive && self.hovered() && self.engaged.is_none() {
            material.specular = (material.specular + 0.10).min(1.);
        }
        let glass = Glass::new(self.visual_rect(allocation))
            .shape(self.shape)
            .material(material);
        Some(if dark_ink {
            glass.role(GlassRole::LightSurface)
        } else {
            glass
        })
    }

    /// Forward moves and releases during capture, even outside the allocation.
    /// The action fires once on release inside, or on focused activation.
    pub fn interact(&mut self, allocation: Rect, event: Event) -> Option<()> {
        let hit = event
            .position()
            .is_some_and(|p| self.contains(allocation, p));
        let gesture = self.input.route(event, hit);
        let activated =
            matches!(gesture, Gesture::Activate) || (hit && matches!(gesture, Gesture::Release(_)));
        if self.responsive && !self.reduced_motion() {
            if self.engaged.is_some() {
                // A tap can begin and end between two frames. Finish a short
                // attack before releasing, keeping the spring's velocity.
                // Passive pointer updates during reconciliation must not
                // restart this pulse or prematurely end it.
                if activated {
                    self.pulse = 0.035 * (1. - self.pressure.value).clamp(0., 1.);
                } else if self.pressed()
                    || matches!(event, Event::Cancel | Event::Focus(false))
                    || matches!(gesture, Gesture::Cancel | Gesture::Release(_))
                {
                    self.pulse = 0.;
                }
            } else if activated {
                self.pressure.snap(1.);
            }
            if (self.pressed() && self.hovered()) || self.pulse > 0. {
                self.pressure.animate_to(1., Spring::INTERACTIVE);
            } else {
                self.pressure.animate_to(0., Self::RELEASE);
            }
        }
        activated.then_some(())
    }

    fn settle(&mut self) {
        self.pulse = 0.;
        self.pressure.snap(0.);
    }

    pub fn step(&mut self, dt: f32) -> bool {
        if self.pulse > 0. {
            if !(dt.is_finite() && dt > 0.) {
                return true;
            }
            let attack = dt.min(self.pulse);
            self.pressure.step(attack);
            self.pulse -= attack;
            if self.pulse > 0. {
                return true;
            }
            self.pressure.animate_to(0., Self::RELEASE);
            return self.pressure.step(dt - attack);
        }
        self.pressure.step(dt)
    }

    /// Place nested children relative to the visual top-left. The second
    /// argument is the current local content box. No clipping or input
    /// routing is implied. A flat parent creates only a coordinate group.
    #[cfg(feature = "drawing")]
    pub fn compose(
        &self,
        group: &mut Group<'_>,
        allocation: Rect,
        children: impl FnOnce(&mut Group<'_>, Rect),
    ) {
        let r = self.visual_rect(allocation);
        if !(r.width > 0. && r.height > 0. && r.center().is_finite()) {
            return;
        }
        let local = Rect::new(0., 0., r.width, r.height);
        if let Some(lens) = self.lens(allocation) {
            group.surface(lens, |inner| children(inner, local));
        } else {
            group.group(Vec2::new(r.x, r.y), |inner| children(inner, local));
        }
    }

    /// Bind sharp foreground ink for one frame. Painters receive the animated
    /// rectangle in group coordinates. Use the result with Paint::draw or
    /// paint_controls. No closure is stored in the persistent control state.
    #[cfg(feature = "drawing")]
    pub fn content<'a>(&'a self, front: impl Fn(&mut Canvas, Rect) + 'a) -> impl Paint + 'a {
        self.layers(|_, _| {}, front)
    }

    /// Paint a base below the lens and content above it. In flat mode the
    /// two painters still run in order, without a new optical pass.
    #[cfg(feature = "drawing")]
    pub fn layers<'a>(
        &'a self,
        base: impl Fn(&mut Canvas, Rect) + 'a,
        front: impl Fn(&mut Canvas, Rect) + 'a,
    ) -> impl Paint + 'a {
        SurfaceInk {
            surface: self,
            base,
            front,
        }
    }
}

#[cfg(feature = "drawing")]
impl Paint for Surface {
    fn lens(&self, bounds: Rect) -> Option<Glass> {
        self.lens(bounds)
    }
    fn focused(&self) -> bool {
        self.focused()
    }
    fn focus_geometry(&self, bounds: Rect) -> (Rect, Shape) {
        (self.bounds(bounds), self.shape)
    }
}

#[cfg(feature = "drawing")]
struct SurfaceInk<'a, B, F> {
    surface: &'a Surface,
    base: B,
    front: F,
}

#[cfg(feature = "drawing")]
impl<B, F> Paint for SurfaceInk<'_, B, F>
where
    B: Fn(&mut Canvas, Rect),
    F: Fn(&mut Canvas, Rect),
{
    fn paint_base(&self, canvas: &mut Canvas, bounds: Rect) {
        (self.base)(canvas, self.surface.visual_rect(bounds));
    }
    fn lens(&self, bounds: Rect) -> Option<Glass> {
        self.surface.lens(bounds)
    }
    fn paint_front(&self, canvas: &mut Canvas, bounds: Rect) {
        (self.front)(canvas, self.surface.visual_rect(bounds));
    }
    fn focused(&self) -> bool {
        self.surface.focused()
    }
    fn focus_geometry(&self, bounds: Rect) -> (Rect, Shape) {
        (self.surface.bounds(bounds), self.surface.shape)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: Rect = Rect::new(0., 0., 120., 40.);

    #[test]
    fn dark_text_keeps_its_light_support_when_a_press_clears_the_glass() {
        let mut resting = Material::regular();
        resting.finish.adaptation = -0.8;
        for reduced in [false, true] {
            let mut s = Surface::new(resting).interactive();
            s.set_reduced_motion(reduced);
            assert_eq!(s.lens(R).unwrap().role, GlassRole::LightSurface);
            s.interact(R, Event::Press(R.center()));
            s.step(1.);
            let held = s.lens(R).unwrap();
            assert_eq!(held.material.finish, Material::lens().finish);
            assert_eq!(held.role, GlassRole::LightSurface);
            assert_eq!(s.interact(R, Event::Release(R.center())), Some(()));
        }
    }

    #[test]
    fn lift_tracks_drag_and_reentry_without_moving_the_hit_region() {
        let mut s = Surface::new(Material::regular()).interactive();
        let p = R.center();
        s.interact(R, Event::Press(p));
        s.step(0.03);
        let mid = s.lens(R).unwrap();
        assert!(mid.rect.height > R.height);
        assert!(mid.material.frost < Material::regular().frost);
        assert!(mid.material.frost > Material::lens().frost);
        assert!(!s.step(1.));
        let active = s.lens(R).unwrap();
        assert_eq!(active.material.finish, Material::lens().finish);
        let edge = Vec2::new(-1., p.y);
        assert!(active.contains(edge) && !s.contains(R, edge));
        s.interact(R, Event::Move(edge));
        assert!(s.step(0.035));
        let departing = (s.pressure.value, s.pressure.velocity);
        assert!(s.pressed() && !s.hovered() && departing.1 < 0.);
        s.interact(R, Event::Move(p));
        assert_eq!(departing, (s.pressure.value, s.pressure.velocity));
        assert!(!s.step(1.));
        assert_eq!(s.interact(R, Event::Release(edge)), None);
        assert!(!s.step(2.));
        assert_eq!(s.visual_rect(R), R);
        assert_eq!(
            s.lens(R).unwrap().material.finish,
            Material::regular().finish
        );
    }

    #[test]
    fn tap_and_controller_pulse_survive_frame_splitting_and_cancellation() {
        let mut tap = Surface::clear().interactive();
        let mut key = tap;
        key.interact(R, Event::Focus(true));
        assert_eq!(key.interact(R, Event::Activate), Some(()));
        tap.interact(R, Event::Press(R.center()));
        assert_eq!(tap.interact(R, Event::Release(R.center())), Some(()));
        assert_eq!(tap.pressure(), 0.);
        assert!(tap.step(f32::NAN));
        assert!(tap.step(0.05));
        for _ in 0..5 {
            key.interact(R, Event::Move(R.center()));
            assert!(key.step(0.01));
        }
        assert!((tap.pressure() - key.pressure()).abs() < 1e-5);
        assert!(tap.pressure() > 0.5);
        assert!(!tap.step(2.));
        assert_eq!(tap.visual_rect(R), R);
        for cancel in [Event::Cancel, Event::Focus(false)] {
            tap.interact(R, Event::Focus(true));
            tap.interact(R, Event::Activate);
            tap.interact(R, cancel);
            assert!(!tap.step(0.01));
            assert_eq!(tap.pressure(), 0.);
        }
    }

    #[test]
    fn reduced_motion_uses_static_lens_feedback_without_committing() {
        let mut s = Surface::clear().interactive_with(Material::regular());
        s.interact(R, Event::Press(R.center()));
        assert!(s.step(0.01));
        s.set_reduced_motion(true);
        assert!(!s.step(0.01));
        assert_eq!(s.visual_rect(R), R);
        assert_eq!(
            s.lens(R).unwrap().material.finish,
            Material::regular().finish
        );
        s.set_enabled(false);
        assert!(!s.pressed());
        assert_eq!(s.lens(R).unwrap().material.finish, Material::clear().finish);
        assert_eq!(s.interact(R, Event::Release(R.center())), None);
    }

    #[test]
    fn surface_keeps_capture_and_hit_geometry_when_restyled() {
        let mut s = Surface::clear().circle();
        assert_eq!(s.bounds(R), Rect::new(40., 0., 40., 40.));
        assert!(!s.contains(R, Vec2::new(10., 20.)));
        let edge = Vec2::new(79.9, 20.);
        s.interact(R, Event::Focus(true));
        s.interact(R, Event::Press(edge));
        s.step(0.06);
        assert!(!s.lens(R).unwrap().contains(edge));
        let pose = s.visual_rect(R);
        s.set_material(None);
        assert!(s.lens(R).is_none() && s.pressed() && s.focused());
        assert_eq!(s.visual_rect(R), pose);
        s.set_material(Some(Profile::matte().material()));
        assert_eq!(s.interact(R, Event::Release(edge)), Some(()));
        assert_eq!(s.interact(R, Event::Release(edge)), None);
    }

    #[test]
    fn surface_cancels_and_can_deliver_actions_without_motion() {
        let mut s = Surface::flat().shape(Shape::Rounded(3.));
        let click = Vec2::new(5., 5.);
        for cancel in [Event::Cancel, Event::Focus(false)] {
            s.interact(R, Event::Press(click));
            s.interact(R, cancel);
            assert_eq!(s.interact(R, Event::Release(click)), None);
        }
        s.interact(R, Event::Press(click));
        assert_eq!(s.interact(R, Event::Release(click)), Some(()));
        assert!(s.pressure() > 0.);
        s.set_reduced_motion(true);
        assert_eq!(s.visual_rect(R), R);
        s.set_reduced_motion(false);
        s = s.responsive(false);
        s.interact(R, Event::Focus(true));
        assert_eq!(s.interact(R, Event::Activate), Some(()));
        assert!(!s.step(0.016));
        s.set_enabled(false);
        assert_eq!(s.interact(R, Event::Activate), None);
    }

    #[cfg(feature = "drawing")]
    #[test]
    fn surface_preserves_local_ink_and_batches_peers_without_extra_flat_passes() {
        use crate::{
            controls::paint_controls,
            view::{Composition, Ink},
        };
        for scale in [1., 1.25, 2.] {
            let mut scene = Composition::new((640, 320), scale);
            for glass in [true, false] {
                scene.reset((640, 320), scale);
                let panel = Surface::flat();
                let item = if glass {
                    Surface::frosted()
                } else {
                    Surface::flat()
                };
                let draws = std::cell::Cell::new(0);
                let ink = |c: &mut Canvas, r: Rect| {
                    draws.set(draws.get() + 1);
                    c.dot(r.center().x, r.center().y, 3., Ink(0xffffff, 1.));
                };
                let first = item.layers(ink, ink);
                let second = item.content(ink);
                scene.root().group(Vec2::new(10., 12.), |ui| {
                    panel.compose(ui, Rect::new(12., 20., 260., 80.), |inner, local| {
                        assert_eq!(inner.origin(), Vec2::new(22., 32.));
                        assert_eq!(local, Rect::new(0., 0., 260., 80.));
                        paint_controls(inner, &[(&first, R), (&second, Rect { x: 130., ..R })]);
                    });
                });
                assert_eq!(draws.get(), 3);
                assert_eq!(scene.pass_count(), if glass { 2 } else { 1 });
                assert_eq!(
                    scene.drawing().accents.layers().len(),
                    if glass { 2 } else { 0 }
                );
            }
        }
    }
}

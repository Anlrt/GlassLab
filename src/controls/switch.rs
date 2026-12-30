//! A binary switch with a glass thumb and a vector track.
#[cfg(feature = "drawing")]
use super::Paint;
use super::{Event, Gesture, Interaction};
#[cfg(feature = "drawing")]
use crate::view::{Canvas, Ink};
use crate::{
    fluid::{Deformation, Droplet, substeps},
    optics::{Animated, Glass, GlassRole, Material, Rect, Spring, Vec2},
};

const SNAP: Spring = Spring::new(0.43, 0.33);
const THUMB: Vec2 = Vec2::new(228., 198.);
const THROW: f32 = 240.;

// Use the original reference dimensions for motion so small and large
// switches respond identically. Wide tracks extend the travel, not the thumb.
fn scale(track: Rect) -> f32 {
    (track.height / 148.).min(track.width / 414.)
}

fn travel(track: Rect) -> f32 {
    track.width - 174. * scale(track)
}

#[derive(Clone, Copy, Debug)]
struct Grip {
    down: f32,
    midpoint: f32,
    span: f32,
    threshold: f32,
    dragged: bool,
}

/// A press toggles the switch. Dragging commits the side containing the
/// thumb's center on release, even if the last motion hasn't been drawn yet.
///
/// Bounds describe the **track**, in logical points. The thumb intentionally
/// extends past it. Allow a margin of about one quarter of the track height.
#[derive(Clone, Copy, Debug)]
pub struct GlassSwitch {
    input: Interaction,
    value: bool,
    position: Animated,
    thumb: Droplet,
    grip: Option<Grip>,
    material: Material,
}

impl GlassSwitch {
    pub(crate) fn restyle(&mut self, next: Self) {
        self.material = next.material;
    }

    /// Create a settled switch.
    pub fn new(value: bool) -> Self {
        Self {
            input: Interaction::default(),
            value,
            position: Animated::new(value as u8 as f32, SNAP),
            thumb: Droplet::default(),
            grip: None,
            material: Material::clear(),
        }
    }

    control_input!();

    /// Set the lens material, leaving the track unchanged.
    pub fn material(mut self, material: Material) -> Self {
        self.material = material;
        self
    }

    /// Last committed state, independent of drag previews and motion.
    pub fn value(&self) -> bool {
        self.value
    }

    /// Current logical side under the thumb, before committing a drag.
    pub fn preview(&self) -> bool {
        self.target() >= 0.5
    }

    /// Current animated fraction along the track. Can briefly overshoot.
    pub fn position(&self) -> f32 {
        self.position.value
    }

    /// Requested fraction, continuous while dragging, otherwise 0 or 1.
    pub fn target(&self) -> f32 {
        self.position.target
    }

    /// Set the application value without emitting an action.
    pub fn set_value(&mut self, value: bool) {
        if self.pressed() {
            self.input.route(Event::Cancel, false);
        }
        self.grip = None;
        self.value = value;
        self.seek(value as u8 as f32, SNAP);
    }

    fn seek(&mut self, target: f32, spring: Spring) {
        if self.input.reduced_motion() {
            self.position.snap(target);
        } else {
            self.position.animate_to(target, spring);
        }
    }

    fn settle(&mut self) {
        self.position.snap(self.target());
        self.thumb = Droplet::default();
    }

    /// Thumb bounds before deformation, for hosts morphing between controls.
    pub fn thumb_rect(&self, track: Rect) -> Rect {
        let center = track.center() + Vec2::X * ((self.position() - 0.5) * travel(track));
        Rect::centered(center, THUMB * scale(track))
    }

    /// Current animated deformation for blending with a different shape.
    pub fn deformation(&self) -> Deformation {
        let mut d = self.thumb.sample();
        d.strain *= 0.83;
        d.flow *= 0.83;
        d
    }

    /// Lens in the same coordinate system as the track.
    pub fn thumb(&self, track: Rect) -> Glass {
        self.deformation()
            .apply(Glass::new(self.thumb_rect(track)).material(self.material))
            .role(GlassRole::Handle)
    }

    /// Feed an event in local coordinates. Returns only committed changes.
    pub fn interact(&mut self, track: Rect, event: Event) -> Option<bool> {
        self.interact_with_thumb(track, event, self.thumb(track))
    }

    /// Like [Self::interact], but hit test the actual lens during a morph
    /// between a switch and another component. The track still sets travel.
    pub fn interact_with_thumb(&mut self, track: Rect, event: Event, thumb: Glass) -> Option<bool> {
        let point = event.position();
        let on_thumb = point.is_some_and(|p| thumb.contains(p));
        let hit = scale(track) > 0.
            && travel(track).is_finite()
            && (on_thumb || point.is_some_and(|p| Glass::new(track).contains(p)));
        let value = match self.input.route(event, hit) {
            Gesture::Press(p) => {
                let grab = if on_thumb {
                    p - thumb.rect.center()
                } else {
                    Vec2::ZERO
                };
                self.thumb.set_grip(2. * grab / (THUMB * scale(track)));
                self.grip = Some(Grip {
                    down: p.x,
                    midpoint: track.center().x + grab.x,
                    span: travel(track),
                    threshold: (5. * scale(track)).clamp(2., 5.).min(travel(track) * 0.25),
                    dragged: false,
                });
                return None;
            }
            Gesture::Drag(p) => {
                self.drag_to(p);
                return None;
            }
            Gesture::Release(p) => {
                self.drag_to(p);
                if self.grip.take()?.dragged {
                    self.preview()
                } else {
                    !self.value
                }
            }
            Gesture::Activate => !self.value,
            Gesture::Step(n) => n > 0,
            Gesture::Cancel => {
                self.grip = None;
                self.seek(self.value as u8 as f32, SNAP);
                return None;
            }
            Gesture::None => return None,
        };
        let changed = self.value != value;
        self.set_value(value);
        changed.then_some(value)
    }

    fn drag_to(&mut self, point: Vec2) {
        if let Some(grip) = &mut self.grip {
            grip.dragged |= (point.x - grip.down).abs() >= grip.threshold;
            if grip.dragged {
                let target = 0.5 + (point.x - grip.midpoint) / grip.span;
                self.seek(target.clamp(0., 1.), Spring::INTERACTIVE);
            }
        }
    }

    /// Advance the spring and droplet. Returns whether to request another frame.
    pub fn step(&mut self, dt: f32) -> bool {
        if self.input.reduced_motion() {
            return false;
        }
        if !dt.is_finite() || dt <= 0. {
            return self.pressed()
                || self.position.step(0.)
                || self.deformation() != Deformation::default();
        }
        let pressure = self.pressed() as u8 as f32;
        // A stationary thumb can still compress, rebound or settle. Its
        // velocity stays zero, so the exact droplet solver needs one step.
        if self.position.settled() {
            return self.thumb.step(dt, THUMB, Vec2::ZERO, pressure);
        }
        let mut moving = false;
        for h in substeps(dt) {
            let speed = self.position.velocity;
            moving = self.position.step(h);
            let velocity = Vec2::X * (THROW * (0.5 * (speed + self.position.velocity)));
            moving |= self.thumb.step(h, THUMB, velocity, pressure);
            if !moving {
                break;
            }
        }
        moving
    }
}

#[cfg(feature = "drawing")]
impl GlassSwitch {
    /// Draw just the switch substrate for a host sharing the thumb with
    /// another shape. The symbols and colors follow the moving lens.
    pub fn paint_track(&self, c: &mut Canvas, track: Rect, opacity: f32) {
        let scale = scale(track);
        if scale <= 0. || opacity <= 0. {
            return;
        }
        let opacity = opacity.clamp(0., 1.) * if self.enabled() { 1. } else { 0.4 };
        let on = self.position().clamp(0., 1.);
        let radius = track.height.min(track.width) * 0.5;
        let center = track.center();
        let half = travel(track) * 0.5;
        let appearance = c.appearance();
        let contrast = appearance.increase_contrast;
        let backing = if contrast {
            Ink(0x58708a, opacity)
        } else if appearance.reduce_transparency {
            Ink(0x071832, opacity)
        } else {
            Ink(0x071832, 0.93 * opacity)
        };
        c.fill(track, radius, backing);
        c.fill(track, radius, Ink(0x12d6ae, opacity * on));
        c.line(
            [center.x - half, center.y - 18. * scale],
            [center.x - half, center.y + 18. * scale],
            if contrast { 9. } else { 7. } * scale,
            if contrast {
                Ink(0x061b2b, opacity * on)
            } else {
                Ink(0xf3ffff, opacity * 0.88 * on)
            },
        );
        c.outline(
            Rect::centered(center + Vec2::X * half, Vec2::splat(40. * scale)),
            20. * scale,
            if contrast { 8. } else { 6. } * scale,
            Ink(
                0xf3ffff,
                opacity * if contrast { 1. } else { 0.86 } * (1. - on),
            ),
        );
    }
}

#[cfg(feature = "drawing")]
impl Paint for GlassSwitch {
    fn focused(&self) -> bool {
        self.input.focused()
    }

    fn paint_base(&self, c: &mut Canvas, bounds: Rect) {
        self.paint_track(c, bounds, 1.);
    }

    fn lens(&self, bounds: Rect) -> Option<Glass> {
        (scale(bounds) > 0.).then(|| self.thumb(bounds))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACK: Rect = Rect::new(72., 55., 414., 148.);

    #[test]
    fn a_thumb_press_outside_the_rail_still_toggles_exactly_once() {
        for s in [0.125, 1., 3.] {
            let r = Rect::new(13., -80., TRACK.width * s, TRACK.height * s);
            let mut toggle = GlassSwitch::new(false);
            assert_eq!(toggle.thumb(r).role, GlassRole::Handle);
            let p = toggle.thumb_rect(r).center() + Vec2::Y * 90. * s;
            assert!(!Glass::new(r).contains(p));
            assert_eq!(toggle.interact(r, Event::Press(p)), None);
            assert!(toggle.pressed());
            assert_eq!(toggle.interact(r, Event::Release(p)), Some(true));
            assert_eq!(toggle.interact(r, Event::Release(p)), None);
            assert!(toggle.value());
        }
    }

    #[test]
    fn off_center_drag_commits_the_release_position_without_waiting_for_render() {
        let mut toggle = GlassSwitch::new(true);
        let p = toggle.thumb_rect(TRACK).center() - Vec2::X * 88.;
        toggle.interact(TRACK, Event::Press(p));
        toggle.interact(TRACK, Event::Move(p - Vec2::X * 80.));
        assert!(toggle.preview());
        assert!((toggle.target() - 2. / 3.).abs() < 1e-5);
        toggle.interact(TRACK, Event::Move(p - Vec2::X * 125.));
        assert!(!toggle.preview());
        assert!(toggle.value());
        assert_eq!(
            toggle.interact(TRACK, Event::Release(p + Vec2::X * 600.)),
            None
        );
        assert_eq!(toggle.target(), 1.);
        toggle.interact(TRACK, Event::Press(p));
        assert_eq!(
            toggle.interact(TRACK, Event::Release(p - Vec2::X * 600.)),
            Some(false)
        );
        assert_eq!(toggle.position(), 1.);
        assert_eq!(toggle.target(), 0.);
    }

    #[test]
    fn cancellation_disabling_and_focus_loss_roll_back_a_preview() {
        let start = TRACK.center();
        let end = start + Vec2::X * 95.;
        let mut toggle = GlassSwitch::new(false);
        for event in [Some(Event::Cancel), Some(Event::Focus(false)), None] {
            toggle.interact(TRACK, Event::Focus(true));
            toggle.interact(TRACK, Event::Press(start));
            toggle.interact(TRACK, Event::Move(end));
            toggle.step(0.08);
            assert!(toggle.preview());
            if let Some(event) = event {
                assert_eq!(toggle.interact(TRACK, event), None);
            } else {
                toggle.set_enabled(false);
                assert_eq!(toggle.interact(TRACK, Event::Focus(true)), None);
                assert_eq!(toggle.interact(TRACK, Event::Activate), None);
                assert!(!toggle.focused());
            }
            assert_eq!(toggle.interact(TRACK, Event::Release(end)), None);
            assert!(!toggle.pressed() && !toggle.value() && !toggle.preview());
            toggle.step(0.4);
            toggle.step(0.4);
        }
    }

    #[test]
    fn keyboard_steps_and_reversals_preserve_motion_until_reduced() {
        let mut toggle = GlassSwitch::new(false);
        assert_eq!(toggle.interact(TRACK, Event::Activate), None);
        toggle.interact(TRACK, Event::Focus(true));
        assert_eq!(toggle.interact(TRACK, Event::Step(1)), Some(true));
        assert_eq!(toggle.interact(TRACK, Event::Step(1)), None);
        assert!(toggle.step(0.));
        assert!(toggle.step(0.085));
        let sample = (toggle.position(), toggle.deformation());
        assert_eq!(toggle.interact(TRACK, Event::Step(-1)), Some(false));
        assert_eq!(sample, (toggle.position(), toggle.deformation()));
        for _ in 0..180 {
            toggle.step(1. / 120.);
        }
        assert!(!toggle.step(1. / 120.));
        assert_eq!(toggle.position(), 0.);
        assert_eq!(toggle.deformation(), Deformation::default());
        assert_eq!(toggle.interact(TRACK, Event::Activate), Some(true));
        toggle.step(0.08);
        toggle.set_reduced_motion(true);
        assert!(toggle.value());
        assert_eq!(toggle.position(), 1.);
        assert_eq!(toggle.deformation(), Deformation::default());
        assert_eq!(toggle.interact(TRACK, Event::Activate), Some(false));
        assert_eq!(toggle.position(), 0.);
        assert!(!toggle.step(0.1));
    }
}

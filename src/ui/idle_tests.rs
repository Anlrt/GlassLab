use super::*;
use crate::{
    controls::{GlassSwitch, Slider, Surface},
    fluid::Deformation,
    optics::Vec2,
};

const R: Rect = Rect::new(0., 0., 120., 36.);
const DT: f32 = 1. / 120.;

#[test]
fn settled_siblings_stay_asleep_and_repeated_input_advances_once() {
    let mut ui = Ui::default();
    ui.sync(
        (0..500).map(|key| Node::new(key, R, Surface::clear())),
        false,
    );
    ui.input(Event::Move(R.center()));
    assert!(!ui.step(DT));
    assert!(ui.active.is_empty() && !ui.dirty);
    ui.input(Event::Press(R.center()));
    for _ in 0..10 {
        ui.input(Event::Move(R.center()));
    }
    assert_eq!(ui.active, [499]);
    assert!(ui.step(DT));
    let mut reference = Surface::clear();
    reference.interact(R, Event::Press(R.center()));
    reference.step(DT);
    assert_eq!(
        ui.get::<Surface>(499).unwrap().pressure(),
        reference.pressure()
    );
    // Surface compresses visually but retains its original hit region.
    assert!(!ui.dirty);
    assert!(!ui.step(5.));
    assert!(!ui.step(DT));
    ui.input(Event::Release(R.center()));
    assert!(ui.step(DT));
    assert_eq!(ui.active, [499]);
    assert_eq!(ui.drain().count(), 1);
}

#[test]
fn focus_wakes_held_motion_even_after_a_zero_time_probe() {
    let mut ui = Ui::default();
    ui.sync([Node::new(1, R, Slider::new(0.5).direct(true))], false);
    assert!(!ui.step(DT));
    ui.focus(Some(1));
    assert!(!ui.step(0.));
    assert!(ui.step(DT));
    for _ in 0..240 {
        ui.step(DT);
    }
    assert!(ui.active.is_empty());
    assert_ne!(
        ui.get::<Slider>(1).unwrap().deformation(),
        Deformation::default()
    );
    assert!(ui.step(0.));
    assert!(!ui.step(DT));
    ui.focus(None);
    assert!(ui.step(DT));
}

#[test]
fn reordered_motion_tracks_the_key_and_refreshes_the_final_hit_region() {
    let mut ui = Ui::default();
    ui.sync(
        [
            Node::new(0, R, Surface::flat()),
            Node::new(1, R, GlassSwitch::new(false)),
        ],
        false,
    );
    assert!(!ui.step(DT));
    assert!(ui.set_value(1, Value::Toggle(true)));
    assert!(ui.step(DT));
    assert_eq!(ui.active, [1]);
    ui.sync([Node::new(1, R, GlassSwitch::new(true))], false);
    assert!(ui.step(DT));
    assert_eq!(ui.active, [0]);
    for _ in 0..240 {
        ui.focus(None);
        if !ui.step(DT) {
            break;
        }
    }
    assert!(ui.active.is_empty() && ui.dirty);
    let thumb = ui.get::<GlassSwitch>(1).unwrap().thumb_rect(R);
    let p = Vec2::new(thumb.center().x, -2.);
    ui.input(Event::Press(p));
    assert_eq!(ui.captured(), Some(1));
    ui.sync([], false);
    assert!(!ui.step(DT));
    assert!(ui.active.is_empty());
}

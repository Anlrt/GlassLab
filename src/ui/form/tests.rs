use super::*;
use crate::{controls::Event, routing::Source};
const R: Rect = Rect::new(0., 0., 500., 300.);

#[test]
fn shaped_lens_keeps_capture_and_animated_material_across_rebuilds() {
    let mut form = Form::default();
    let key = Key::ROOT.child("action");
    let draw = |f: &mut Form<'static>| {
        f.build(R, false, |ui| {
            ui.key(key)
                .button("Open")
                .size(120., 40.)
                .shape(Shape::Continuous(10.))
                .material(Material::regular())
                .interactive()
                .clicked()
        })
    };
    assert!(!draw(&mut form));
    let r = form.ui.bounds(key).unwrap();
    // Inside this corner, outside the default capsule.
    let edge = Vec2::new(r.x + 2., r.y + 2.);
    form.ui.input(Event::Press(edge));
    form.ui.step(0.03);
    let before = form.ui.get::<GlassButton>(key).unwrap().surface(r);
    assert!(before.rect.height > r.height);
    assert!(!draw(&mut form));
    let after = form.ui.get::<GlassButton>(key).unwrap().surface(r);
    assert_eq!(after.material.frost, before.material.frost);
    assert_eq!(after.rect, before.rect);
    assert_eq!(form.ui.captured(), Some(key));
    form.ui.input(Event::Release(edge));
    assert!(draw(&mut form));
    assert!(!draw(&mut form));
}

#[test]
fn nested_fit_fill_padding_and_spacers_share_input_rects() {
    let mut form = Form::default();
    let mut volume = 0.25;
    let key = Key::ROOT.child("volume");
    form.build(R, false, |ui| {
        ui.row(|ui| {
            ui.button("A").width(60.);
            ui.spacer();
            ui.key(key).slider("", &mut volume).size(160., 32.);
        })
        .gap(10.)
        .padding(10.);
    });
    let r = form.ui.bounds(key).unwrap();
    assert_eq!(r, Rect::new(330., 16., 160., 32.));
    form.ui.input(Event::Press(r.center()));
    assert_eq!(form.ui.captured(), Some(key));
    assert_eq!(volume, 0.25);
    form.ui.input(Event::Release(r.center()));
    assert!(form.has_commits());
    form.build(R, false, |ui| {
        ui.key(key).slider("", &mut volume).range(0.0..=1.);
    });
    assert_eq!(volume, 0.5);
    assert!(!form.has_commits());
}

#[test]
fn clicks_do_not_replay_or_transfer_to_a_replacement() {
    let mut form = Form::default();
    let button = |f: &mut Form<'static>| f.build(R, false, |ui| ui.button("Action").commits());
    assert_eq!(button(&mut form), 0);
    for _ in 0..2 {
        form.ui.action(Event::Activate, Source::Controller, false);
    }
    assert_eq!(button(&mut form), 2);
    assert_eq!(button(&mut form), 0);
    form.ui.action(Event::Activate, Source::Keyboard, false);
    form.build(R, false, |ui| {
        assert!(!ui.surface(Surface::clear()).clicked())
    });
    assert!(!form.has_commits());
}

#[test]
fn ids_preserve_capture_across_reorder_and_cancel_without_writing() {
    let mut form = Form::default();
    let mut values = [0.1, 0.3];
    let mut build = |f: &mut Form<'_>, keys: [usize; 2]| {
        f.build(R, false, |ui| {
            for i in keys {
                ui.id(i).slider("Value", &mut values[i]);
            }
        })
    };
    build(&mut form, [0, 1]);
    let key = Key::ROOT.child(0usize);
    let at = form.ui.bounds(key).unwrap().center();
    form.ui.input(Event::Press(at));
    build(&mut form, [1, 0]);
    assert_eq!(form.ui.captured(), Some(key));
    assert_ne!(form.ui.bounds(key).unwrap().center(), at);
    assert_eq!(form.ui.get::<Slider>(key).unwrap().preview(), 0.5);
    form.ui.input(Event::Cancel);
    build(&mut form, [1, 0]);
    assert_eq!(values, [0.1, 0.3]);
    assert_eq!(form.ui.get::<Slider>(key).unwrap().preview(), 0.1);
}

#[test]
fn automatic_keys_survive_translation_and_unchanged_builds_settle() {
    let mut f = Form::default();
    let mut wifi = false;
    let k = f.build(R, true, |ui| ui.toggle("Wi-Fi", &mut wifi).key());
    f.ui.focus(Some(k));
    f.ui.input(Event::Activate);
    let next = f.build(R, true, |ui| ui.toggle("Сеть", &mut wifi).key());
    assert!(wifi);
    assert_eq!(next, k);
    assert_eq!(f.ui.focused(), Some(k));
    assert!(!f.ui.step(1. / 60.));
    f.build(R, true, |ui| {
        ui.enabled(false, |ui| {
            ui.toggle("Wi-Fi", &mut wifi);
        })
    });
    assert!(f.ui.focused().is_none());
    assert!(!f.ui.get::<GlassSwitch>(k).unwrap().enabled());
}

#[test]
fn explicit_measurer_and_overlay_use_the_same_content_size() {
    struct Metrics;
    impl MeasureText for Metrics {
        fn measure_text(&self, _: &str, size: f32, bold: bool, scale: f32) -> Vec2 {
            assert!(bold);
            assert_eq!(scale, 1.25);
            Vec2::new(70., size)
        }
    }
    let mut f = Form::default();
    let key = Key::ROOT.child(9);
    f.measured(R, true, &Metrics, 1.25, |ui| {
        ui.stack(|ui| {
            ui.key(key).button("Save").fit();
        })
        .padding(4.)
        .align(Align::End, Align::Center)
        .height(76.);
    });
    assert_eq!(f.ui.bounds(key).unwrap(), Rect::new(386., 16., 110., 44.));
}

#[test]
fn filters_and_host_changes_supersede_queued_edits() {
    let mut f = Form::default();
    let mut selection = 0;
    f.build(R, false, |ui| {
        ui.segments(&["alpha", "beta"], &mut selection);
    });
    assert!(f.input(Event::Step(1)));
    f.build(R, false, |ui| {
        ui.segments(&["new"], &mut selection);
    });
    assert_eq!(selection, 0);
    let mut n = 12.;
    let build = |f: &mut Form<'static>, n: &mut f32| {
        f.build(R, false, |ui| {
            ui.slider("Angle", n)
                .range(0.0..=90.)
                .increment(1.)
                .animated(false)
                .key()
        })
    };
    let k = build(&mut f, &mut n);
    f.ui.focus(Some(k));
    assert!(f.input(Event::Step(1)));
    n = 72.;
    build(&mut f, &mut n);
    assert_eq!(n, 72.);
    assert_eq!(f.ui.get::<Slider>(k).unwrap().value(), 72.);
    assert!(f.ui.get::<Slider>(k).unwrap().reduced_motion());
}

#[test]
fn long_drags_do_not_accumulate_transient_changes() {
    let mut form = Form::default();
    let mut value = 0.;
    let k = form.build(R, false, |ui| ui.slider("", &mut value).key());
    let r = form.ui.bounds(k).unwrap();
    assert!(!form.input(Event::Press(r.center())));
    for x in 0..300 {
        assert!(!form.input(Event::Move(Vec2::new(x as f32, r.center().y))));
        assert!(form.ui.changes.is_empty());
    }
    assert!(form.input(Event::Release(r.center())));
    form.build(R, false, |ui| {
        ui.slider("", &mut value);
    });
    assert_eq!(value, 0.5);
}

use super::*;
use crate::{controls::*, optics::Vec2};

const R: Rect = Rect::new(0., 0., 120., 36.);
const P: Vec2 = Vec2::new(83., 18.);

#[test]
fn reorder_preserves_press_and_restyles_without_replaying() {
    let mut ui = Ui::default();
    let a = || Node::new(1, R, Surface::clear());
    let b = || Node::new(2, Rect { x: 160., ..R }, GlassButton::new("More"));
    ui.sync([a(), b()], false);
    ui.input(Event::Press(P));
    ui.step(0.06);
    let p = ui.get::<Surface>(1).unwrap().pressure();
    assert!(p > 0.);
    ui.sync([b(), Node::new(1, R, Surface::flat())], false);
    assert_eq!(ui.captured(), Some(1));
    let state = ui.get::<Surface>(1).unwrap();
    assert_eq!(state.pressure(), p);
    assert!(state.material().is_none());
    ui.input(Event::Release(P));
    ui.sync([a(), b()], false);
    ui.input(Event::Release(P));
    assert_eq!(
        ui.drain().collect::<Vec<_>>(),
        [Change {
            key: 1,
            phase: Phase::Commit,
            value: Value::Action
        }]
    );
    assert!(!ui.step(5.));
    assert!(!ui.step(0.));
}

#[test]
fn same_host_value_retains_preview_and_external_update_wins() {
    let mut ui = Ui::default();
    let slider = |v| Node::new("depth", R, Slider::new(v));
    ui.sync([slider(0.2)], false);
    ui.input(Event::Press(P));
    let live = ui.get::<Slider>("depth").unwrap().preview();
    assert!(live > 0.5);
    assert_eq!(ui.drain().next().unwrap().phase, Phase::Preview);
    ui.sync([slider(0.2)], false);
    assert!(!ui.set_value("depth", Value::Number(0.2)));
    assert_eq!(ui.get::<Slider>("depth").unwrap().preview(), live);
    ui.sync([slider(0.8)], false);
    assert_eq!(ui.captured(), None);
    ui.input(Event::Release(P));
    assert_eq!(ui.get::<Slider>("depth").unwrap().value(), 0.8);
    assert_eq!(
        ui.drain().map(|c| c.phase).collect::<Vec<_>>(),
        [Phase::Cancel]
    );
    assert!(ui.set_value("depth", Value::Number(0.3)));
    assert!(!ui.set_value("depth", Value::Number(f32::NAN)));
    assert!(!ui.set_value("depth", Value::Toggle(false)));
    assert_eq!(ui.drain().count(), 0);
}

#[test]
fn removal_replacement_disable_and_exit_end_a_gesture_once() {
    for mode in 0..5 {
        let mut ui = Ui::default();
        let tile = || Node::new(1, R, GlassTile::new("Wi-Fi", false));
        ui.sync([tile()], false);
        ui.input(Event::Press(P));
        match mode {
            0 => ui.sync([], false),
            1 => ui.sync([Node::new(1, R, GlassButton::new("New"))], false),
            2 => ui.sync([tile().enabled(false)], false),
            3 => ui.sync([tile().input_enabled(false)], false),
            _ => {
                assert!(ui.set_value(1, Value::Toggle(true)));
            }
        }
        assert_eq!(ui.captured(), None);
        ui.input(Event::Release(P));
        assert_eq!(
            ui.drain().map(|c| c.phase).collect::<Vec<_>>(),
            [Phase::Cancel]
        );
        ui.sync([], false);
        assert!(ui.is_empty() && ui.index.is_empty());
        assert!(!ui.step(0.01));
    }
}

#[test]
fn rebuilding_under_a_stationary_pointer_rechecks_the_widget_and_menu_row() {
    let mut ui = Ui::default();
    ui.sync([Node::new(1, R, Surface::flat())], true);
    ui.input(Event::Move(P));
    assert!(ui.get::<Surface>(1).unwrap().hovered());
    ui.sync([Node::new(1, R, GlassMenu::new(&["A", "B"], 0))], true);
    assert_eq!(ui.get::<GlassMenu>(1).unwrap().preview(), 1);
    ui.sync(
        [Node::new(1, R, GlassMenu::new(&["A", "B", "C", "D"], 0))],
        true,
    );
    assert_eq!(ui.get::<GlassMenu>(1).unwrap().preview(), 2);
    assert!(ui.set_value(1, Value::Index(3)));
    let menu = ui.get::<GlassMenu>(1).unwrap();
    assert!(menu.hovered() && menu.marker().shown());
    assert_eq!((menu.value(), menu.preview()), (3, 2));
    assert!(ui.drain().all(|change| change.phase != Phase::Commit));
}

#[test]
fn filtered_choices_do_not_keep_focus_or_a_stale_row_after_reappearing() {
    let mut ui = Ui::default();
    let choices = &["A", "B"];
    let menu = |labels| Node::new(1, R, GlassMenu::new(labels, 1));
    ui.sync([menu(choices)], true);
    ui.focus(Some(1));
    ui.sync([menu(&[])], true);
    let empty = ui.get::<GlassMenu>(1).unwrap();
    assert_eq!(ui.focused(), None);
    assert_eq!(empty.preview(), 0);
    assert!(!empty.focused() && !empty.marker().shown());
    ui.sync([menu(choices)], true);
    assert!(!ui.get::<GlassMenu>(1).unwrap().focused());
    assert!(ui.drain().all(|change| change.phase != Phase::Commit));
    assert!(!ui.step(0.01));
}

#[test]
fn nested_siblings_reuse_local_names_and_focus_survives_reordering() {
    let mut ui = Ui::default();
    let a = Key::ROOT.child("a").child("toggle");
    let b = Key::ROOT.child("b").child("toggle");
    for reverse in [false, true] {
        ui.build(Rect::new(4., 2., 256., 44.), true, |g| {
            let keys = if reverse { ["b", "a"] } else { ["a", "b"] };
            for slot in g.place(Layout::row().gap(8.), keys.map(Item::new)) {
                g.group(slot, |sub| {
                    let [toggle] = sub.place(Layout::overlay().padding(4.), [Item::new("toggle")]);
                    sub.add(toggle, GlassSwitch::new(false));
                });
            }
        });
        if !reverse {
            ui.focus(Some(b));
        }
        assert_eq!(ui.focused(), Some(b));
        assert_eq!(ui.len(), 2);
        assert_eq!(ui.bounds(a).unwrap().x, if reverse { 140. } else { 8. });
    }
    ui.action(Event::Activate, Source::Controller, false);
    ui.action(Event::Activate, Source::Controller, true);
    assert_eq!(ui.drain().count(), 1);
    assert_eq!(ui.get::<GlassSwitch>(b).unwrap().position(), 1.);
    assert!(!ui.step(0.001));
}

#[test]
fn retained_entries_follow_keys_through_insert_and_compaction() {
    let mut ui = Ui::default();
    for n in 0..40 {
        let keys = [n + 1, n + 3, n, n + 2];
        ui.sync(
            keys.map(|i| {
                Node::new(
                    i,
                    Rect {
                        x: i as f32 * 120.,
                        ..R
                    },
                    Slider::new(i as f32 / 50.),
                )
            }),
            false,
        );
        for (i, key) in keys.into_iter().enumerate() {
            assert_eq!(ui.index[&key], i);
            assert_eq!(ui.get::<Slider>(key).unwrap().value(), key as f32 / 50.);
        }
        assert_eq!(ui.index.len(), 4);
        assert_eq!(ui.len(), 4);
        assert_eq!(ui.drain().count(), 0);
    }
}

#[test]
#[should_panic(expected = "duplicate UI key")]
fn duplicate_keys_cannot_steal_capture() {
    let mut ui = Ui::default();
    ui.sync([0, 0].map(|i| Node::new(i, R, Surface::clear())), false);
}

#[cfg(feature = "drawing")]
#[test]
fn paint_is_repeatable_and_keeps_peers_on_the_same_plane() {
    use crate::view::{Composition, Ink};
    let mut ui = Ui::default();
    ui.sync(
        [
            Node::new("switch", R, GlassSwitch::new(false)),
            Node::new("icon", Rect { x: 140., ..R }, Surface::clear().circle()),
        ],
        false,
    );
    let mut frame = Composition::new((640, 300), 1.);
    for _ in 0..2 {
        frame.reset((640, 300), 1.);
        let mut painted = false;
        GlassPanel::new().draw(
            &mut frame.root(),
            Rect::new(12., 16., 300., 120.),
            |group| {
                ui.paint_with(group, |key, c, r| {
                    assert_eq!(key, "icon");
                    assert_eq!(r.center(), Vec2::new(200., 18.));
                    c.dot(r.center().x, r.center().y, 6., Ink(0xffcc00, 1.));
                    painted = true;
                });
            },
        );
        assert!(painted);
        assert_eq!(frame.pass_count(), 2);
        assert_eq!(ui.drain().count(), 0);
    }
}

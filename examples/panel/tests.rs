use super::*;
use KeyCode::*;

fn panel(size: Size) -> Panel {
    let mut p = Panel::default();
    p.resize(size);
    p.state.open.snap(1.);
    p
}

fn settle(p: &mut Panel) {
    for _ in 0..180 {
        if !p.step(1. / 60.) {
            return;
        }
    }
    panic!("panel did not return to idle");
}

#[test]
fn no_thumb_until_editing_and_capture_survives_drag_outside() {
    for size in [(1600, 900), (650, 384), (930, 1440), (3840, 2160)] {
        let mut p = panel(size);
        let at = p.layout().point(Action::Display, 0.2);
        p.pointer(Some(at));
        settle(&mut p);
        assert!(p.frame(size).layers.is_empty());
        p.press(at);
        settle(&mut p);
        assert!((p.state.rails[0].value.value - 0.2).abs() < 0.001);
        assert_eq!(p.frame(size).layers.len(), 1);
        for end in [0., 1.] {
            p.pointer(Some(Vec2::new(end * size.0 as f32, 0.)));
            settle(&mut p);
            assert_eq!(p.state.rails[0].value.value, end);
            let lens = p.frame(size).layers[0].scene.layers()[0].parts[0];
            let rail_end = p.layout().point(Action::Display, end).x / p.layout().scale;
            assert!((lens.rect.x + lens.rect.width * end - rail_end).abs() < 0.001);
        }
        p.release();
        settle(&mut p);
        assert!(p.frame(size).layers.is_empty());
    }
}

#[test]
fn rail_label_does_not_jump_to_a_new_value() {
    let mut p = panel(SIZE);
    let label = p.layout().point(Action::Display, 0.12) - Vec2::new(0., 34.);
    p.press(label);
    p.release();
    settle(&mut p);
    assert_eq!(p.state.rails[0].value.value, 0.64);
    assert_eq!(p.state.rails[0].lift.value, 0.);
    p.wheel(1.);
    p.step(1. / 60.);
    assert!(p.state.rails[0].lift.value > 0.);
    assert_eq!(p.state.wall, 0);
}

#[test]
fn click_between_frames_and_focus_loss() {
    let mut p = panel(SIZE);
    p.press(p.layout().point(Action::Sound, 0.6));
    p.release();
    p.step(1. / 60.);
    assert!(p.state.rails[1].lift.value > 0.);
    p.press(p.layout().point(Action::Sound, 0.4));
    p.cancel();
    settle(&mut p);
    assert!(p.frame(SIZE).layers.is_empty());
    assert!(p.state.held.is_none());
}

#[test]
fn controller_navigation_and_background_switching_do_not_move_unrelated_values() {
    let mut p = panel(SIZE);
    p.key(ArrowUp, false);
    assert_eq!(p.state.focus, Some(Action::Sound));
    p.key(ArrowLeft, false);
    p.step(1. / 60.);
    assert!(p.state.rails[1].lift.value > 0.);
    assert_eq!(p.state.rails[0].lift.value, 0.);
    p.key(PageUp, false);
    assert_eq!(p.state.wall, WALLS.len() - 2);
    p.key(KeyW, false);
    assert_eq!(p.state.wall, 0);
    p.key(KeyT, false);
    p.key(KeyM, false);
    settle(&mut p);
    assert_eq!(p.state.caption.value, 0.);
    assert_eq!(p.state.tint.value, 1.);
    assert_eq!(p.state.clarity.value, 1.);
    assert!((p.state.rails[1].value.value - 0.74).abs() < 0.001);
    assert_eq!(p.state.rails[0].value.value, 0.64);
}

#[test]
fn backdrop_click_toggles_without_activating_hidden_tiles() {
    let mut p = panel(SIZE);
    let at = p.layout().point(Action::Wifi, 0.);
    p.press(Vec2::ZERO);
    p.release();
    settle(&mut p);
    assert_eq!(p.state.open.value, 0.);
    p.press(at);
    p.release();
    settle(&mut p);
    assert_eq!(p.state.open.value, 1.);
    assert_eq!(p.state.wifi.value, 1.);
    p.press(at);
    p.release();
    assert_eq!(p.state.wifi.target, 0.);
    assert!(!p.key(Escape, false));
    assert!(!p.key(Escape, true));
    assert!(p.key(Escape, false));
}

#[test]
fn dragging_moves_render_and_pointer_space_together() {
    let mut p = panel(SIZE);
    let initial = p.layout().point(Action::Tint, 0.);
    p.press(Vec2::new(1220., 78.));
    p.pointer(Some(Vec2::new(-200., 6000.)));
    p.release();
    settle(&mut p);
    let moved = p.layout().point(Action::Tint, 0.);
    assert!(moved.x < initial.x && moved.y > initial.y && moved.y < SIZE.1 as f32);
    p.press(moved);
    p.release();
    assert_eq!(p.state.tint.target, 1.);
    p.key(KeyR, false);
    assert_eq!(p.layout().point(Action::Tint, 0.), initial);
}

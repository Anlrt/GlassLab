use super::*;
use Input::*;

fn settle(home: &mut Home) {
    for _ in 0..180 {
        if !home.step(1. / 60.) {
            home.draw();
            return;
        }
    }
    panic!("still redrawing after three seconds");
}

fn click(home: &mut Home, p: Vec2) {
    home.input(PointerMove(p));
    home.input(PointerDown(p));
    home.input(PointerUp(p));
    settle(home);
}
fn page_button(home: &Home, library: bool) -> Vec2 {
    let rect = home.header.bounds(Action::Pages).unwrap();
    rect.center() + Vec2::X * (if library { 0.25 } else { -0.25 } * rect.width)
}
fn popup(home: &mut Home, a: Action) {
    let r = home.overlay_target();
    let p = home.popup.bounds(a).unwrap().center() + Vec2::new(r.x, r.y);
    click(home, p);
}

#[test]
fn drag_between_pages_cancels_or_commits_and_preserves_selection() {
    let mut h = Home::new(1_000);
    h.input(Right);
    let a = page_button(&h, false);
    let b = page_button(&h, true);
    h.input(PointerDown(a));
    h.input(PointerMove(b));
    h.step(1. / 30.);
    assert_eq!(h.header.captured(), Some(Action::Pages));
    assert!(!h.library);
    h.input(Cancel);
    h.input(PointerUp(b));
    settle(&mut h);
    assert!(!h.library);
    for reduced in [false, true] {
        if reduced {
            h.input(Reduce);
        }
        h.input(PointerDown(a));
        h.input(PointerMove(b));
        h.input(PointerUp(b));
        assert!(h.library);
        h.input(Library);
        settle(&mut h);
        assert_eq!(h.selected(), Some(1));
        assert_eq!(
            h.header
                .get::<SegmentedControl>(Action::Pages)
                .unwrap()
                .value(),
            0
        );
    }
}

#[test]
fn appearance_shortcuts_preserve_modal_capture_focus_and_preview() {
    let mut h = Home::new(100);
    h.input(Audio);
    settle(&mut h);
    let key = Action::Channel(0);
    let rect = h.popup.bounds(key).unwrap();
    let panel = h.overlay_target();
    let start = h
        .popup
        .get::<GlassSlider>(key)
        .unwrap()
        .thumb(rect)
        .rect
        .center()
        + Vec2::new(panel.x, panel.y);
    let end = start - Vec2::X * 78.;
    h.input(PointerDown(start));
    h.input(PointerMove(end));
    let focus = h.popup.focused();
    let preview = h.popup.get::<GlassSlider>(key).unwrap().preview();
    assert!(preview < h.channels[0]);
    for (input, contrast, opaque) in [
        (Contrast, true, false),
        (Transparency, true, true),
        (Contrast, false, true),
        (Transparency, false, false),
    ] {
        h.input(input);
        h.step(1. / 60.);
        h.draw();
        assert_eq!(h.graphics.appearance.increase_contrast, contrast);
        assert_eq!(h.graphics.appearance.reduce_transparency, opaque);
        assert!(!h.reduced);
        assert_eq!(h.popup.captured(), Some(key));
        assert_eq!(h.popup.focused(), focus);
        assert_eq!(h.popup.bounds(key), Some(rect));
        assert_eq!(h.popup.get::<GlassSlider>(key).unwrap().preview(), preview);
    }
    h.input(PointerUp(end));
    assert_eq!(h.channels[0], preview);
    assert!(h.popup.captured().is_none());
}

#[test]
fn directional_round_trip_preserves_each_selection_and_locks_dialog() {
    let mut h = Home::new(1000);
    h.input(Right);
    h.input(Library);
    h.input(Down);
    let before = h.selected();
    assert_eq!(before, Some(6));
    h.input(Confirm);
    settle(&mut h);
    for input in [Next, Next, Prev, Audio, Library, Filter, Scroll(600.)] {
        assert!(!h.input(input));
        assert_eq!(h.selected(), before);
        assert!(h.library && !h.filtered);
        assert!(matches!(
            h.popup.focused(),
            Some(Action::Accept | Action::Dismiss)
        ));
    }
    assert!(h.slide.open());
    h.input(Back);
    settle(&mut h);
    assert_eq!(h.selected(), before);
    h.input(Back);
    assert!(!h.library);
    assert_eq!(h.selected(), Some(1));
    assert!(!h.input(Back));
    assert_eq!(h.overlay(), Some(Overlay::Quit));
    h.input(Right);
    assert!(h.input(Confirm));
}

#[test]
fn pointer_round_trip_outside_press_never_clicks_through() {
    let mut h = Home::new(50);
    let library = page_button(&h, true);
    click(&mut h, library);
    assert!(h.library);
    let item = h.active().list.bounds(1).unwrap().center();
    click(&mut h, item);
    assert_eq!(h.overlay(), Some(Overlay::Details(1)));
    let pos = page_button(&h, false);
    h.input(PointerDown(pos));
    settle(&mut h);
    h.input(PointerUp(pos));
    assert!(h.library && h.overlay().is_none());
    click(&mut h, item);
    popup(&mut h, Action::Accept);
    assert!(h.favorites[1]);
    assert_eq!(h.selected(), Some(1));
    click(&mut h, pos);
    assert!(!h.library);
}

#[test]
fn dismiss_reveals_offscreen_focus_and_forgets_old_hover() {
    let mut h = Home::new(1_000);
    h.input(Reduce);
    h.input(Library);
    h.input(Scroll(1_000.));
    assert!(!h.semantics().iter().any(|node| node.focused));
    h.input(Audio);
    h.input(Back);
    assert!(h.semantics().iter().any(|node| node.focused));
    let card = h.active().list.bounds(0).unwrap().center();
    h.input(PointerDown(card));
    h.input(PointerUp(card));
    assert_eq!(h.overlay(), Some(Overlay::Details(0)));
    h.input(PointerDown(Vec2::ZERO));
    h.input(PointerUp(Vec2::ZERO));
    assert!(h.overlay().is_none());
    assert!(h.scroll_point.is_none());
}

#[test]
fn disappearing_opener_has_safe_fallback_and_empty_filter_recovers() {
    let mut h = Home::new(4);
    h.input(Filter);
    h.input(Confirm);
    h.input(Right);
    h.input(Confirm);
    settle(&mut h);
    assert_eq!(h.selected(), Some(3));
    h.input(Confirm);
    h.input(Right);
    h.input(Confirm);
    settle(&mut h);
    assert_eq!(h.selected(), None);
    assert_eq!(h.drawn, 0);
    h.input(Confirm);
    assert!(h.overlay().is_none());
    h.input(Filter);
    assert!(h.selected().is_some());
    h.input(Confirm);
    h.favorites.clear();
    h.refresh_filter();
    h.input(Back);
    settle(&mut h);
    assert_eq!(h.selected(), None);
}

#[test]
fn interrupt_audio_then_resize_and_cancel_slider_capture() {
    let mut h = Home::new(100);
    h.input(Audio);
    h.step(0.13);
    let t = h.slide.progress();
    h.input(Back);
    assert_eq!(h.slide.progress(), t);
    h.step(0.04);
    let t = h.slide.progress();
    h.input(Audio);
    assert_eq!(h.slide.progress(), t);
    h.resize((900, 800));
    settle(&mut h);
    let first = h.channels[0];
    h.input(Right);
    assert!(h.channels[0] > first);
    let committed = h.channels[0];
    let rect = h.overlay_target();
    let p = h.popup.bounds(Action::Channel(0)).unwrap().center() + Vec2::new(rect.x, rect.y);
    h.input(PointerDown(p));
    h.input(PointerMove(p - Vec2::new(120., 0.)));
    assert_eq!(h.popup.captured(), Some(Action::Channel(0)));
    h.input(Cancel);
    h.input(PointerUp(p));
    assert_eq!(h.channels[0], committed);
    assert!(h.popup.captured().is_none());
    h.input(Back);
    h.input(Reduce);
    assert!(!h.step(0.));
    assert!(h.overlay().is_none());
    h.input(Audio);
    settle(&mut h);
    popup(&mut h, Action::Dismiss);
    assert!(h.overlay().is_none());
}

#[test]
fn keyboard_and_controller_restore_the_opener_after_a_model_change() {
    for controller in [false, true] {
        for reduced in [false, true] {
            let mut h = Home::new(8);
            h.controller = controller;
            if reduced {
                h.input(Reduce);
            }
            h.input(Right);
            h.input(Confirm);
            h.input(Next);
            assert_eq!(h.popup.focused(), Some(Action::Accept));
            assert_eq!(h.selected(), Some(1));
            h.step(1. / 30.);
            h.active_mut().list.set_items([6, 3, 1, 7]);
            h.active_mut().list.focus(3);
            h.input(Back);
            if !reduced {
                assert_eq!(h.modals.owner(), InputLayer::Blocked);
                for input in [Library, Confirm, Filter, Next] {
                    h.input(input);
                }
                assert!(!h.library && !h.filtered && !h.favorites[1]);
                assert_eq!(h.selected(), Some(3));
            }
            settle(&mut h);
            assert_eq!(h.modals.owner(), InputLayer::Base);
            assert_eq!(h.popup.focused(), None);
            assert_eq!(h.selected(), Some(1));
            h.input(Confirm);
            h.active_mut().list.set_items([6, 3, 7]);
            h.input(Back);
            settle(&mut h);
            assert_eq!(h.selected(), Some(7));
            h.input(Confirm);
            h.active_mut().list.set_items([]);
            h.input(Back);
            settle(&mut h);
            assert_eq!(h.selected(), None);
        }
    }
}

#[test]
fn modal_changes_cancel_header_and_slider_capture_before_release() {
    for reduced in [false, true] {
        let mut h = Home::new(8);
        if reduced {
            h.input(Reduce);
        }
        let library = page_button(&h, true);
        h.input(PointerDown(library));
        assert_eq!(h.header.captured(), Some(Action::Pages));
        h.input(Audio);
        assert_eq!(h.header.captured(), None);
        settle(&mut h);
        let panel = h.overlay_target();
        let key = Action::Channel(0);
        let p = h.popup.bounds(key).unwrap().center() + Vec2::new(panel.x, panel.y);
        h.input(PointerUp(p));
        assert!(!h.library);
        let volume = h.channels[0];
        h.input(PointerDown(p));
        h.input(PointerMove(p - Vec2::X * 100.));
        assert_eq!(h.popup.captured(), Some(key));
        h.input(Back);
        assert_eq!(h.popup.captured(), None);
        settle(&mut h);
        h.input(PointerUp(library));
        assert!(!h.library);
        assert_eq!(h.channels[0], volume);
        click(&mut h, library);
        assert!(h.library);
    }
}

#[test]
fn grid_has_constant_work_under_scroll_and_no_drag_to_click() {
    for n in [10, 100, 1000] {
        let mut h = Home::new(n);
        h.input(Library);
        settle(&mut h);
        let p = h.active().list.bounds(0).unwrap().center();
        h.input(PointerDown(p));
        h.input(PointerMove(p - Vec2::new(0., 900.)));
        h.step(1. / 60.);
        h.input(PointerUp(p));
        assert!(h.overlay().is_none());
        for _ in 0..80 {
            h.input(Down);
            h.step(1. / 60.);
            h.draw();
            assert!(h.drawn <= 24);
            assert!(h.active().cells.len() <= 36);
            assert_eq!(h.canvas.pass_count(), 2);
        }
        let focus = h.selected();
        h.resize((1280, 920));
        settle(&mut h);
        assert_eq!(h.selected(), focus);
        let l = &h.active().list;
        assert_eq!(l.hit(l.bounds(focus.unwrap()).unwrap().center()), focus);
    }
}

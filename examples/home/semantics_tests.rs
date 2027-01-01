use super::{Action, Home, Input, Overlay, art, semantics::Target};
use glass_lab::semantics::{Action as Request, Role};

#[test]
fn only_visible_cards_on_the_active_shelf_are_actionable() {
    let mut h = Home::new(1_000);
    h.input(Input::Reduce);
    let original = h.semantics().remove(0);
    h.input(Input::Library);
    let viewport = h.active().list.viewport();
    let nodes = h.semantics();
    assert!(nodes.len() > 2 && nodes.len() < h.active().list.len());
    for node in &nodes {
        assert_eq!(node.role, Role::Card);
        let b = node.bounds;
        assert!(b.x >= viewport.x && b.y >= viewport.y);
        assert!(b.x + b.width <= viewport.x + viewport.width);
        assert!(b.y + b.height <= viewport.y + viewport.height);
    }
    assert!(!h.perform_semantic(original.key, Request::Activate));
    let offscreen = Target::Card {
        library: true,
        id: 999,
    };
    assert!(!h.perform_semantic(offscreen, Request::Activate));
    let card = nodes[1].key;
    assert_eq!(nodes[1].name, art::title(1));
    assert!(h.perform_semantic(card, Request::Focus));
    assert_eq!(h.selected(), Some(1));
    assert!(h.perform_semantic(card, Request::Activate));
    assert_eq!(h.overlay(), Some(Overlay::Details(1)));
    assert!(!h.perform_semantic(card, Request::Activate));
    let accept = Target::Control(Overlay::Details(1), Action::Accept);
    assert!(h.perform_semantic(accept, Request::Activate));
    assert!(h.favorites[1]);
    h.input(Input::Back);
    h.input(Input::Back);
    assert_eq!(h.overlay(), Some(Overlay::Quit));
    assert!(!h.perform_semantic(accept, Request::Activate));
    assert!(!h.exit);
}

#[test]
fn audio_actions_follow_visibility_and_cannot_reopen_an_outgoing_modal() {
    let mut h = Home::new(40);
    h.input(Input::Audio);
    let dialog = Target::Dialog(Overlay::Audio);
    let row = Target::Control(Overlay::Audio, Action::Channel(1));
    assert!(!h.perform_semantic(row, Request::Increment));
    for _ in 0..180 {
        if !h.step(1. / 60.) {
            break;
        }
    }
    let before = h.channels[1];
    let nodes = h.semantics();
    let slider = nodes.iter().find(|n| n.key == row).unwrap();
    assert_eq!(slider.parent, Some(dialog));
    assert_eq!(slider.name, super::AUDIO_ROWS[1]);
    assert!(matches!(slider.role, Role::Slider { value, .. } if value == before));
    assert!(!h.perform_semantic(row, Request::Activate));
    assert!(h.perform_semantic(row, Request::Increment));
    assert!(h.channels[1] > before);
    assert!(h.perform_semantic(row, Request::Decrement));
    assert!((h.channels[1] - before).abs() < 1e-6);
    assert!(h.perform_semantic(dialog, Request::Dismiss));
    assert!(h.semantics().is_empty());
    assert!(!h.perform_semantic(row, Request::Increment));
    assert!(!h.perform_semantic(dialog, Request::Dismiss));
}

use glass_lab::{
    optics::Rect,
    semantics::{Action::*, Node, Role},
};

const CLIP: Rect = Rect::new(0., 0., 100., 80.);

#[test]
fn clipping_preserves_identity_and_omits_empty_or_invalid_regions() {
    let mut node = Node::new(7, Role::Card, Rect::new(-20., 60., 55., 30.), "Title");
    node.focused = true;
    node.parent = Some(3);
    let visible = node.clone().clipped(CLIP).unwrap();
    assert_eq!(visible.bounds, Rect::new(0., 60., 35., 20.));
    assert!(visible.focused);
    assert_eq!((visible.key, visible.parent), (7, Some(3)));
    for rect in [
        Rect::new(100., 0., 20., 30.),
        Rect::new(10., 20., -5., 30.),
        Rect::new(0., 0., 0., 10.),
        Rect::new(f32::NAN, 1., 10., 10.),
        Rect::new(1., 1., f32::INFINITY, 10.),
    ] {
        assert!(
            Node::new(1, Role::Button, rect, "OK")
                .clipped(CLIP)
                .is_none()
        );
        assert!(node.clone().clipped(rect).is_none());
    }
}

#[test]
fn disabled_nodes_have_no_actions_and_ranges_restrict_steps() {
    for role in [Role::Card, Role::Switch { on: false }, Role::Button] {
        let mut node = Node::new("id", role, CLIP, "Toggle");
        assert_eq!(node.actions(), &[Focus, Activate]);
        node.enabled = false;
        assert!(node.actions().is_empty());
    }
    assert_eq!(
        Node::new(1, Role::Dialog, CLIP, "Sound").actions(),
        &[Dismiss]
    );
    let actions = |value| {
        Node::new(
            2,
            Role::Slider {
                value,
                min: 10.,
                max: 20.,
            },
            CLIP,
            "Level",
        )
        .actions()
    };
    assert_eq!(actions(10.), &[Focus, Increment]);
    assert_eq!(actions(14.), &[Focus, Increment, Decrement]);
    assert_eq!(actions(20.), &[Focus, Decrement]);
    assert!(actions(22.).is_empty());
    assert!(actions(f32::NAN).is_empty());
}

use glass_lab::{
    collection::{Collection, Layout as List},
    controls::{Event, GlassButton, Slider},
    layout::{DuplicateKey, Item, Key, Layout},
    optics::{Rect, Vec2},
    ui::{Form, Node, Phase, Ui},
};

const AREA: Rect = Rect::new(0., 0., 300., 100.);

#[test]
fn rejected_collection_preserves_filtered_selection_scroll_and_press() {
    let mut list = Collection::default();
    list.set_layout(AREA, List::list(50., 0.));
    list.set_reduced_motion(true);
    list.try_set_items(0..10).unwrap();
    list.focus(9);
    list.try_set_items(0..9).unwrap();
    let point = Vec2::new(20., 75.);
    list.press(point);
    let error = list.try_set_items([11, 12, 13, 12]).unwrap_err();
    assert_eq!(
        error,
        DuplicateKey {
            key: 12,
            first: vec![1],
            second: vec![3]
        }
    );
    assert_eq!(list.len(), 9);
    assert_eq!(list.focused(), Some(8));
    assert_eq!(list.offset(), 350.);
    assert_eq!(list.pressed(), Some(8));
    list.try_set_items((0..10).rev()).unwrap();
    assert_eq!(list.focused(), Some(9));
    list.set_items([6, 6, 7]); // trusted, first occurrence still wins
    assert_eq!(list.len(), 2);
}

#[test]
fn invalid_nodes_do_not_cancel_a_preview_or_consume_events() {
    let mut ui = Ui::default();
    let rail = Rect {
        height: 32.,
        ..AREA
    };
    ui.try_sync([Node::new(1, rail, Slider::new(0.1))], false)
        .unwrap();
    ui.input(Event::Press(rail.center()));
    let error = ui
        .try_sync(
            [1, 2, 1].map(|key| Node::new(key, AREA, GlassButton::new("x"))),
            true,
        )
        .unwrap_err();
    assert_eq!(error.to_string(), "duplicate key 1 at [0] and [2]");
    assert_eq!(ui.len(), 1);
    assert_eq!(ui.captured(), Some(1));
    assert_eq!(ui.get::<Slider>(1).unwrap().preview(), 0.5);
    ui.input(Event::Release(rail.center()));
    assert_eq!(
        ui.drain().map(|event| event.phase).collect::<Vec<_>>(),
        [Phase::Preview, Phase::Commit]
    );
}

#[test]
fn group_keys_survive_reordering_and_translation_and_conflicts_name_both_paths() {
    let mut ui = Ui::default();
    let key = Key::ROOT.child(42).child("edit");
    for (ids, text) in [([17, 42], "Edit"), ([42, 17], "Изменить")] {
        ui.try_build(AREA, false, |screen| {
            for group in screen.place(Layout::row(), ids.map(Item::new)) {
                screen.group(group, |row| {
                    let [edit] = row.place(Layout::row(), [Item::new("edit")]);
                    row.add(edit, GlassButton::new(text));
                });
            }
        })
        .unwrap();
        if ids[0] == 17 {
            ui.focus(Some(key));
        }
        assert_eq!(ui.focused(), Some(key));
    }
    let error = ui
        .try_build(AREA, false, |screen| {
            let [a, b] = screen.place(Layout::row(), [Item::new(42), Item::new(17)]);
            screen.group(a, |row| {
                let [edit] = row.place(Layout::row(), [Item::new("edit")]);
                row.add(edit, GlassButton::new("First"));
            });
            screen.group(b, |row| {
                row.node(Node::new(key, AREA, GlassButton::new("Second")));
            });
        })
        .unwrap_err();
    assert_eq!(
        error,
        DuplicateKey {
            key,
            first: vec![0, 0],
            second: vec![1, 0]
        }
    );
    assert_eq!(ui.focused(), Some(key));
    assert_eq!(ui.len(), 2);
}

#[test]
fn form_retries_a_pending_edit_after_rejecting_an_absolute_key_in_another_scope() {
    let mut form = Form::default();
    let mut original = 0.1;
    let key = form
        .try_build(AREA, false, |f| {
            f.id("volume").slider("", &mut original).key()
        })
        .unwrap();
    let before = form.ui.bounds(key).unwrap();
    form.input(Event::Press(before.center()));
    assert!(form.input(Event::Release(before.center())));

    let mut draft = original;
    let error = form
        .try_build(AREA, false, |f| {
            f.row(|row| {
                row.spacer();
                row.key(key).slider("", &mut draft);
            });
            f.spacer();
            f.column(|col| {
                col.row(|row| {
                    row.key(key).button("Conflict");
                });
            });
        })
        .unwrap_err();
    assert_eq!(
        error,
        DuplicateKey {
            key,
            first: vec![0, 1],
            second: vec![2, 0, 0]
        }
    );
    assert_eq!(form.ui.bounds(key), Some(before));
    assert!(form.has_commits());
    assert_eq!(draft, 0.5);
    let commits = form
        .try_build(AREA, false, |f| {
            f.id("volume").slider("", &mut original).commits()
        })
        .unwrap();
    assert_eq!(commits, 1);
    assert_eq!(original, 0.5);
    assert!(!form.has_commits());
}

#[test]
fn empty_form_groups_are_declarations_too() {
    let mut form = Form::default();
    let error = form
        .try_build(AREA, false, |f| {
            f.id("repeat").row(|_| {});
            f.id("repeat").column(|_| {});
        })
        .unwrap_err();
    assert_eq!(error.first, [0]);
    assert_eq!(error.second, [1]);
    assert!(form.ui.is_empty());
}

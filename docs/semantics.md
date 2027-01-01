# Semantic nodes and actions

A host can describe the active controls without a GPU, a window or a running animation. Build a snapshot when an adapter or test requests one. The host supplies labels, stable presentation keys and current state. Glass Lab 0.7.0 has no platform accessibility bridge.

```rust
use glass_lab::{
    optics::Rect,
    semantics::{Action, Node, Role},
};

let viewport = Rect::new(0., 0., 300., 200.);
let mut tile = Node::new(("recent", 42), Role::Card,
                         Rect::new(-20., 0., 100., 80.), "Orbital");
tile.focused = true;
let visible = tile.clipped(viewport).unwrap();
assert_eq!(visible.bounds.width, 80.);
assert!(visible.actions().contains(&Action::Activate));
```

A snapshot is a flat list of nodes. Give each visible presentation a unique [key](identity.md). Set `parent` to the containing dialog's key for nested controls. Use the same logical coordinates as input. For virtualized lists, project `Collection::visible()` and apply `Node::clipped` against the viewport to remove overscan cells.

| Role | Actions when enabled |
| --- | --- |
| Card, button, switch | Focus, activate |
| Slider | Focus, increment and decrement within its range |
| Dialog | Dismiss |

The switch carries its current boolean state. The slider carries a value and finite, increasing bounds. Invalid ranges and out-of-range values suppress its actions. Disabled nodes can still be described and expose no actions.

## Dispatch

1. Keep the requested key and action. List positions can change between the snapshot and the request.
2. Check the current input layer. Only dispatch if the key still exists there and the node's current `actions()` includes the request.
3. Focus the target if needed and invoke the same command that handles keyboard or controller input. A request to focus alone should leave the model unchanged.

[Glass Home](../examples/home/semantics.rs) projects the visible cards of the active shelf, or the topmost dialog and its visible controls. During a blocked exit the snapshot is empty. Dialog keys include the owning overlay so a delayed favorite action cannot confirm a quit dialog. Slider steps use the existing audio controls. This example covers the shelf and dialogs. Header navigation and platform notifications remain outside this snapshot.

# Modal input and focus

`routing::ModalStack<M, K>` tracks the dialog stack for one host screen. Use stable IDs for dialogs (`M`) and focus targets (`K`). A layer can use a `Ui`, a `Collection`, or its own controls. The stack has no window, drawing feature or clock dependency.

## Event loop

1. Call `open(id, focused_key)` when presenting a dialog. On success, cancel gestures in the previous layer and focus a control in the new one. The dialog owns input from the first frame. Keep the existing animation position if this reverses an exit.
2. Route each physical pointer event once through `route(event)`, before transforming coordinates. For keyboard, controller, scroll and accessibility actions, check `owner()`. Dispatch only to the returned layer. Discard `InputLayer::Blocked`, even if the event closed the dialog.
3. Hit test the opening dialog against its current painted bounds. Ignore pointer presses until its controls are visible. An outside press can dismiss it. Keep passing physical releases to the stack even if they land outside the dialog.
4. On a successful `begin_close()`, cancel the dialog's gestures and start its exit. `top()` still identifies the dialog to draw. Commands and pointer input are blocked. A host may reserve a shortcut to reverse the exit with `open` for the same ID. The original opener survives.
5. Use `parent()` to select the model behind the dialog. Call `finish_close` when the exit settles, or immediately for reduced motion. For an asynchronous completion, pass the token captured at the start of **that exit**. A stale completion returns `None`. A successful one identifies the newly exposed layer and a validated key to focus.

Cancel local gestures by sending `Event::Cancel` directly to the departing layer's router or calling `Collection::cancel()`. This rolls back pointer previews. The stack keeps suppressing the physical gesture through release. On physical capture loss, also send `Event::Cancel` through the stack. On window deactivation use `Event::Focus(false)` and stop forwarding input until the window regains focus.

## Restoring a collection

```rust
use glass_lab::{collection::Collection, routing::{ModalStack, InputLayer}};

let mut shelf = Collection::default();
shelf.set_items([10, 20, 30]);
shelf.focus(20);
let mut stack = ModalStack::default();
assert!(stack.open("details", shelf.focused()));
shelf.cancel();

// Removing the open item from favorites leaves a different item at its index.
shelf.set_items([10, 30]);
let exit = stack.begin_close().unwrap();
// Cancel local dialog gestures and play the exit here.
let restore = stack.finish_close(
    exit,
    |key| shelf.bounds(key).is_some(),
    shelf.focused(),
).unwrap();
assert_eq!(restore.layer, InputLayer::Base);
assert_eq!(restore.key, Some(30));
```

The opener wins if it still exists, even after reordering or scrolling off screen. Otherwise the stack validates the supplied fallback. `Collection::focused()` supplies the nearest surviving index when a selected item disappears. An empty collection yields no focus. For other models choose an enabled fallback such as the first available control, or pass `None`.

[Glass Home](../examples/home.rs) uses one popup plane with a reversible transition. For nested dialogs keep each layer's controls and animation state separately. Only the top frame accepts input. A closing frame must finish or reverse before another dialog can open. The gate tracks one pointer sequence per stack. Keyboard repeat policy, platform capture and modal geometry stay with the host.

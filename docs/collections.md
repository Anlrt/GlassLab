# Scrolling collections

[Русский](collections.ru.md) · [Home screen example](../examples/home.rs) · [Measurements](home-performance.md)

Keep one `Collection<K>` per independently scrollable region. Give it stable model IDs and a viewport in logical points. The state and input layer works without the drawing feature. The optional `Cells<K, T>` cache holds transient state such as focus motion. The example below draws one frame with the drawing feature.

```rust
use glass_lab::{
    collection::{Cells, Collection, Layout},
    optics::Rect,
    routing::Direction,
    view::{Composition, Ink},
};

let mut library = Collection::default();
let mut cells = Cells::default();
library.set_layout(Rect::new(12., 20., 936., 500.), Layout::grid(4, 160., 12.));
library.set_items(0_u32..1_000);
library.navigate(Direction::Down);
assert_eq!(library.focused(), Some(4));

let mut frame = Composition::new((960, 540), 1.);
let _moving = library.step(1. / 60.);
cells.sync(&library, |id| format!("Track {id}"));
frame.root().content(|c| {
    cells.paint(&library, c, |c, id, rect, label| {
        let color = if library.focused() == Some(id) { 0x116c74 } else { 0x182b48 };
        c.fill(rect, 20., Ink(color, 1.));
        c.text(label, rect.center().to_array(), 18., Ink(0xffffff, 1.), true, 0.5);
    });
});
```

## Driving a viewport

1. Set the bounds when the viewport changes. Use `Layout::list(row_height, gap)`, `Layout::carousel(item_width, gap)` or `Layout::grid(columns, row_height, gap)`. The cross-axis size comes from the viewport. The host chooses how the column count responds to a resize.
2. Call `set_items` on model changes. The first occurrence of a duplicate ID wins. Rebuilding the key index takes linear time and memory. A temporarily filtered selection falls back to the nearest surviving index. Removing the filter restores the previous key unless the user has made another selection.
3. Map directional keys and controller actions to `navigate`. It returns false at an edge. Use `Next` and `Previous` for linear navigation. Wheel deltas in `scroll_by` are logical points, positive towards later items. Pointer scrolling can move the selection out of view. The next directional input reveals the relevant key.
4. Send `press`, `drag` and `release` in the same logical coordinates as the viewport. Keep routing pointer events to the press owner outside its bounds. A release only returns a key if it matches the original press, the list was not panned and the pointer moved less than five points. Call `cancel` on capture loss.
5. Call `step(seconds)`, sync the cell cache and paint. Render the final frame even when step returns false. Use `set_reduced_motion(true)` to finish the current scroll immediately.

## State and clipping

`visible()` returns absolute rectangles in the viewport's coordinate system, including one extra band before and after the visible range. A band is a carousel item or a grid row. `Cells::sync` retains that range plus at most one offscreen press owner. A departing cell loses transient state. Keep favorites, user edits and other persistent fields in the model. A cell initializer runs only when a key enters the cache. Use `get_mut` for changed content on a retained key.

`Cells::paint` skips offscreen cells, applies the viewport clip and returns the number of submitted cells. `Canvas::clipped` intersects nested rectangular clips for flat shapes, text and tinted ink in local coordinates. It does not clip the optical geometry of a separate glass layer. Glass Home draws the covers as ink and places glass controls and overlays above them.

## Input ownership

[Glass Home](../examples/home.rs) keeps the carousel and grid alive while a modal owns input. Its own `Ui` handles buttons and sliders. The same animated origin maps pointer coordinates and places content. Closing a panel consumes the outgoing gesture, and the underlying collection restores or substitutes its selected key. Platform input and fullscreen handling live in the [desktop adapter](../examples/home/window.rs). The example never launches external applications or changes system audio.

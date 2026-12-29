# A panel driven by application state

[Русский](declarative.ru.md) · [Runnable host](../examples/declarative.rs) · [Glass Controls](../examples/controls.rs)

Keep one `Ui` per independent input context. The application stores committed values. Glass Lab keeps focus, capture, previews and spring motion under stable keys. The UI has no clock, device or window of its own.

```rust
use glass_lab::{
    controls::{Event, GlassSwitch, Slider},
    optics::Rect,
    ui::{Node, Phase, Ui, Value},
};

let mut ui = Ui::default();
let mut muted = false;
let mut volume = 0.6;
let describe = |muted, volume| [
    Node::new("mute", Rect::new(0., 0., 90., 32.), GlassSwitch::new(muted)),
    Node::new("volume", Rect::new(110., 0., 220., 32.), Slider::new(volume)),
];
ui.sync(describe(muted, volume), false);
ui.focus(Some("mute"));
ui.input(Event::Activate);
for change in ui.drain() {
    match (change.phase, change.key, change.value) {
        (Phase::Commit, "mute", Value::Toggle(v)) => muted = v,
        (Phase::Commit, "volume", Value::Number(v)) => volume = v,
        _ => {}
    }
}
ui.sync(describe(muted, volume), false);
assert!(muted);
```

## Host loop

1. Call `sync` with the complete set of siblings after a model, layout or style change. The second argument requests reduced motion. A static screen only needs one declaration. For independent value updates use `set_value`. Use `build` with nested `group`, `place` and `add` for [scoped keys](layout.md). A duplicate key is a programming error. Label data must live as long as its retained UI.
2. Forward each pointer event once, in panel-local points. Map directional actions to `navigate`, adjustments and confirmations to `action`. Use `Focus(false)` when the window loses focus and `disconnect` when a device goes away. [Routing details](controls.md#routing-a-changing-panel).
3. Consume the entire `drain()` iterator. Use previews for temporary labels. Apply only commits to the model. A cancellation discards the preview. Commit handlers run outside layout and painting, so a redraw never runs an action twice.
4. Send updated values back before the next rebuild. Repeating the current committed value preserves a drag. A different value, range, choice list, kind or removal cancels the gesture and the host wins. For an explicit reset to the same value send `Cancel` first. Use `input_enabled(false)` during a fade to preserve the appearance while excluding that target from input.
5. Call `step(seconds)` once per animation frame and paint that frame even when it returns false. Stop scheduling frames at rest until the next event or model change.

## Drawing and custom controls

With feature `drawing`, use `ui.panel(group, bounds, GlassPanel::new(), |g| { ... })` to draw a sheet, a custom underlay and all declared siblings in local coordinates. Use `ui.paint(group)` for just the controls. Both batch peer lenses. Use separate groups for different optical depths.

`Node::new` accepts a switch, a vector or glass slider, a segmented control, menu, tile, button or custom `Surface`. Select `Surface::flat()`, `clear()`, `frosted()` or `new(material)`. With `paint_with` the foreground callback receives the key, canvas and compressed visual bounds. Hit bounds stay stable. To animate changes in layout feed `KeyedMotion::iter()` rectangles into nodes and gate exiting nodes with `input_enabled(motion.interactive(key))`. The host controls optical opacity.

## What changed in the lab

Glass Controls, Quick Settings, Menu, Layers, the inspector and both selector strips use the public API. The lab still paints its custom glass and controls its frame clock. During a drag, inspector parameters change the displayed material immediately. Releasing commits the value. Losing capture, resizing the window or hiding the inspector discards the preview. Replacing a menu under a stationary pointer updates the row highlight.

The [paired CPU comparison](controls.md#comparing-the-two-apis-in-055) covers 10 to 500 switches. For animated scenes, keep keyed state between frames and rebuild declarations when the model or layout changes.

## Migrating an explicit control

For a 0.5.0 switch keep the boolean in the model. Move `GlassSwitch::new(value).material(material)` into a node under a durable key. Replace its individual `interact` and `step` calls with the host loop above. Use `ui.get::<GlassSwitch>(key)` to read the current lens or deformation for a custom renderer. If a custom scene already picks objects and owns capture, route its events with `send(key, event)` instead of also calling `input`. The original explicit controls, composition and renderer APIs remain public.

```powershell
cargo run --no-default-features --example declarative
cargo run --release --example controls
```

# Rust forms

[Русская версия](forms.ru.md) · [Runnable example](../examples/form.rs) · [Explicit declarations](declarative.md)

Keep one `Form` per panel. Use ordinary Rust for loops, conditions and functions. The following code declares a form and returns whether Save was activated since the previous build.

```rust
use glass_lab::{optics::Rect, ui::Form};

let mut form = Form::default();
let (mut wifi, mut bluetooth, mut volume) = (true, false, 40.);
let save = form.build(Rect::new(0., 0., 560., 300.), false, |ui| {
    ui.row(|ui| {
        ui.toggle("Wi-Fi", &mut wifi);
        ui.toggle("Bluetooth", &mut bluetooth);
    }).gap(24.);
    ui.slider("Volume", &mut volume).range(0.0..=100.).increment(1.);
    ui.id("save").button("Save profile").fit().clicked()
});
```

## Host loop

The [Glass Controls example](../examples/controls.rs) uses a form for the seven interactive fields and a custom panel for the material, labels and live numeric values. Reset and the motion switch affect earlier declarations, so the example builds one more time after these actions.

1. Build on first use and after model, layout or language changes. The second argument enables reduced motion for the entire form. A subtree can opt out of animation with `.animated(false)`.
2. Call `form.input(event)` once per input event. When it returns true, call the same build function to consume the commits. After `form.ui.action` or `navigate`, check `form.has_commits()`. These calls discard transient messages. Use `form.ui.get` for current previews or the [lower-level API](declarative.md) for an ordered event stream.
3. Rebuild once more if an action changed fields already declared in the closure. A second build cannot repeat the click. Multiple activations queued together are counted by `commits()`. For a value binding the last commit wins. If the host changed the value before the build, the host wins.
4. Redraw on input and while `form.ui.step(seconds)` reports motion. Paint the final frame too. With feature `drawing`, use `form.paint`, `paint_with` for custom surface icons, or `form.panel` inside a glass panel. Pointer events must use the same local coordinates. No animation-only frame needs a new declaration.

The eight calls are `toggle`, `tile`, `slider`, `glass_slider`, `segments`, `menu`, `button` and `surface`. Typed modifiers include `material`, `accent`, `status`, `range` and `increment` where supported. Use `style` for a typed low-level adjustment. Bindings never store a mutable reference. Borrowed labels and choices must remain valid while the form retains them.

## Layout and identity

An implicit column holds the roots. Rows and columns have an eight point gap. Controls normally share the available width at their preferred height. Use `fit`, `fill`, `width`, `height`, `size`, `fill_width(weight)` and `fill_height(weight)` to change this. Groups support `padding`, `insets`, `align` and `gap`. A flexible `spacer()` consumes leftover space. A `stack` overlays siblings on one optical plane. Use separate groups for distinct optical depths. For exact label widths use `Form::measured` with host text metrics. The default uses a character count estimate.

Static siblings use positional IDs independent of label text. For lists, call `ui.id(item.id)` before each control or group to keep state across insertions and reordering. Use `ui.key(key)` for a global key that can move between parents. Keep keys unique. A control's `.key()` gives access to focus, bounds and typed previews. `ui.enabled(false, |ui| { ... })` disables a subtree.

Run `cargo run --release --no-default-features --example form` without creating a graphics device.

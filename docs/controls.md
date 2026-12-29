# Building a panel with Glass Lab

The [standalone example](../examples/controls.rs) uses all eight components. The same file runs in a window or renders a PNG without the desktop feature. Only the optional [window adapter](../examples/controls/window.rs) needs winit. The two Windows applications share a [gamepad adapter](../support/gamepad.rs) outside the library.

## Start with one control

Use a local path while working from a source checkout. Both projects can keep their own event loops.

```toml
[dependencies]
glass-lab = { path = "../GlassLab", default-features = false, features = ["drawing"] }
```

Create controls once. Send input in logical points and call `step` with elapsed seconds. An application can test the interaction model with the `drawing` feature omitted.

```rust
use glass_lab::{
    controls::{Event, GlassPanel, GlassSlider, GlassSwitch, paint_controls},
    optics::{Rect, Vec2},
    view::Composition,
};

let panel = Rect::new(48., 32., 490., 112.);
let toggle = Rect::new(32., 40., 90., 32.);
let track = Rect::new(164., 32., 292., 48.);
let mut enabled = GlassSwitch::new(true);
let mut gain = GlassSlider::new(60.).range(0.0..=100.0).increment(5.);
let mut scene = Composition::new((640, 200), 1.);

// Send focus only to the current target. Map Right or D-pad Right to one step.
gain.interact(track, Event::Focus(true));
assert_eq!(gain.interact(track, Event::Step(1)), Some(65.));

// A pointer event from the parent uses the same translation as the drawing.
let origin = Vec2::new(panel.x, panel.y);
let pointer = origin + track.center();
gain.interact(track, Event::Press(pointer).local(origin));
gain.interact(track, Event::Cancel);
assert_eq!(gain.value(), 65.);

// Repeat for each requested frame. Advance every control, even when
// the previous one requested another frame.
let another_frame = enabled.step(1. / 60.) | gain.step(1. / 60.);
scene.reset((640, 200), 1.);
GlassPanel::new().draw(&mut scene.root(), panel, |ui| {
    paint_controls(ui, &[(&enabled, toggle), (&gain, track)]);
});
assert_eq!(scene.pass_count(), 2);
let drawing = scene.drawing();
// Submit drawing to the application's compositor, then request another
// frame if another_frame is true.
```

Use [Compositor](composition.md) for a host-owned backdrop. The example uses `Studio` with the included backgrounds instead.

## Custom surfaces

Use `Surface` when the built-in controls have the right interaction but you want to draw the content yourself. Keep the surface in application state. Borrow it for the duration of a frame with `content` or `layers`. The library stores no drawing callbacks between frames.

```rust
use glass_lab::{
    controls::{Event, Surface, paint_controls},
    optics::{Rect, Shape},
    view::{Composition, Ink},
};

let mut save = Surface::frosted().shape(Shape::Rounded(16.));
let bounds = Rect::new(32., 24., 160., 52.);
let mut frame = Composition::new((320, 100), 1.);

// Forward the host's events in the same space as bounds.
save.interact(bounds, Event::Press(bounds.center()));
save.set_material(None); // Keep the gesture, remove the lens.
let committed = save.interact(bounds, Event::Release(bounds.center())).is_some();
assert!(committed);

let needs_next_frame = save.step(1. / 60.);
let item = save.content(|canvas, face| {
    let accent = Ink(0x99ffed, 1.);
    canvas.dot(face.x + 24., face.center().y, 5., accent);
    canvas.text("Save", face.center().to_array(), 18., accent, true, 0.5);
});
paint_controls(&mut frame.root(), &[(&item, bounds)]);
```

- Start with `Surface::clear()`, `Surface::frosted()`, `Surface::new(material)` or `Surface::flat()`. Use `set_material(Some(material))` to restore glass. A flat element keeps its painters and emits no lens.
- The default shape is a capsule. `circle()` fits the shorter side and centers the result. `shape(Shape::Rounded(radius))` uses the full allocation. Use `contains` for the stable hit test. The painters receive `visual_rect` in the current group, including the animated press.
- `layers(base, front)` draws base ink before refraction and sharp foreground ink afterwards. Batch peers in one `paint_controls` call. For a panel containing child controls, `compose` supplies a new local origin and the current local content box. It does not clip children or deliver events.
- `responsive(false)` disables built-in press motion and hover lighting while keeping actions. `set_reduced_motion(true)` removes motion. `set_enabled(false)` clears capture and focus. Hosts that draw flat icons can use `hovered()` and `pressure()` directly.

The [surface example](../examples/surfaces.rs) combines these techniques. The [inspector](../src/bin/lab/draw.rs) uses stable bounds for Reset and Save while scaling the icon and text inside each pressed face.

## Components and actions

| Type | Bounds in local points | Committed result from interact |
| --- | --- | --- |
| `GlassPanel` | Surface and local origin for its children | Container only. No clipping or event routing. |
| `GlassButton` | Capsule | `Some(())` on activation or release inside the button |
| `GlassTile` | Capsule with a badge, title and optional status | Boolean. A click toggles, left and right set the state. |
| `GlassSwitch` | Track. The animated thumb extends past it. | Boolean on click, release after a drag, activation or directional step |
| `GlassSlider` | Full horizontal hit area including the thumb | Bounded number, with a round glass lens |
| `Slider` | Full horizontal hit area including the thumb | Bounded number, with a vector thumb |
| `SegmentedControl` | Horizontal row of equal slots | Index on release or step. Activate cycles through the labels. |
| `GlassMenu` | Vertical list, excluding outer padding and title | Index on click or activation. Navigation moves the preview. |

- Keep the same control instance across frames. `value()` is committed state. `preview()` is the current candidate. A value control returns `Some` only for a change. Use `set_value` for updates from outside the UI.
- Send `Press`, subsequent `Move` events and the final `Release` to the captured control even beyond its edges. A release supplies the final pointer position. Use `Cancel` on lost capture. Send `Focus(false)` when the window loses focus.
- The host selects the focused control and maps keyboard and controller buttons to `Step(i32)` or `Activate`. Repeat only directional input. Ignore activation repeats. The host chooses how to handle multiple pointers and overlapping controls.
- `set_enabled(false)` cancels capture and clears focus. `set_reduced_motion(true)` removes interpolation while retaining the current choice. Use `Slider::step_in` to account for the actual rail length when animating a bank of vector sliders.
- Redraw when an input changes the scene. After each tick paint even the final settled frame. Stop scheduling animation frames once all controls return false. A static layout can reuse its last drawing.

## Routing a changing panel

The optional [router](../src/routing.rs) works without a window or the drawing feature. [Glass Controls](../examples/controls.rs) uses it to dispatch to individual controls. The original single-control API remains available.

1. Keep one `Router<K>` for one pointer and its focus context. Give each target a stable key. Publish the layout in navigation order through `update`. Higher z wins. When z is equal the last painted target wins.
2. Register resting bounds for buttons and add `click()` to cancel release behind an overlay. A draggable target keeps capture beyond the viewport. Include an overhanging thumb with `lens()`. Use `enabled(false)` for a fading exit. Deliver cancellations to the old control before dropping it.
3. Use `Target::space` to apply the panel offset once. For physical pixels use `Space::default().scaled(scale).translated(origin).clipped(viewport).translated(-scroll)`. For logical input omit the pixel scale. A clip stays fixed as its children scroll.
4. Forward each pointer event through `route`. Deliver all returned key/event pairs in order to the matching control's `interact` method using local bounds. Handle events returned by `update` too, even if the pointer has stayed still. Only commit when the control reports a change.
5. Use `navigate` for focus movement and `action(Event::Step(1), source, repeat)` for increasing the focused value. Set `scope(anchor)` on nested rows and `neighbor(direction, key)` at explicit entry and exit points. Closing the scope returns focus to its anchor. Keyboard focus can use a static indicator while controller focus uses an animated lens.
6. Send `Cancel` on capture loss and `Focus(false)` on deactivation. Call `disconnect(Source::Controller)` when the controller goes away. Suppress inactive input and handle physical button repeat in the adapter.

See [layout and keyed motion](layout.md) for sizing, transitions and optical groups.

## Optical passes and storage

Import `Paint` for a single control's `draw` method. Pass a slice of non-overlapping siblings to `paint_controls` to paint all tracks, then the lenses, then foreground ink and focus. This lets several lenses sample the same backdrop. Use a separate batch for a foreground element that must refract its siblings. A panel with multiple peer lenses uses two planned passes including the base. This count differs from the number of GPU draw calls.

`Composition::reset(size, scale)` starts a fresh frame, retaining canvas capacity and the main two planes' per-lens buffers. It resets the light, backdrop and previous overlay state. Newly built labels and extra optical layers can still allocate. The host controls when to rebuild the frame.

## Control benchmark

### Comparing the two APIs in 0.5.5

Run the [paired comparison](../tools/README.md#explicit-and-declarative-switches) with `--host-only` to measure work on the CPU. Both implementations build the same 1920 × 1080 scene. The explicit path changes each switch directly. The declarative path calls `Ui::sync` when the model changes, once every 12 steps. Both advance motion and rebuild the drawing on every step.

The table gives the median of five run averages on a Ryzen 9 9900X in a release build. Each path warms up for 12 frames and measures 24. The test alternates execution order and checks values, motion, lens bounds and two planned passes outside the timer.

| Switches | Explicit µs/frame | Declarative µs/frame | Difference µs/frame |
| ---: | ---: | ---: | ---: |
| 10 | 2.383 | 2.488 | +0.105 |
| 50 | 11.762 | 12.371 | +0.609 |
| 100 | 24.121 | 24.467 | +0.346 |
| 500 | 117.000 | 122.154 | +5.154 |

These short samples cover switch updates, simulation and composition. They exclude GPU work, presentation, pointer picking and initial allocation. The numbers depend on the frequency of model changes. To measure rendering too, run the GPU workload below with and without `--declarative` on the same adapter.

### GPU workload and 0.5.0 baseline

Use [the comparison script](../tools/README.md) with `-Controls` for host cost, total time and planned passes or with `-Display` for presentation intervals. New controls reports include the adapter, driver and workload. Keep the adjacent benchmark metadata when importing 0.5.0 reports.

```powershell
$env:WGPU_BACKEND = 'dx12'
cargo run --release --no-default-features --features drawing --example control_stress
$env:WGPU_BACKEND = 'vulkan'
cargo run --release --no-default-features --features drawing --example control_stress
```

The [benchmark](../examples/control_stress.rs) draws independent switches at 1920 × 1080 with a fixed size per switch. It reverses them every 12 steps. Each run warms up for 12 frames and measures 80 frames, waiting for the GPU every four frames. The table shows the 0.5.0 baseline, with medians of three run averages on a GeForce RTX 5070 Ti. The render target stays offscreen. These values do not predict refresh rate, input latency or integrated GPU performance.

| Switches | Passes | DX12 host µs | DX12 total ms | Vulkan host µs | Vulkan total ms |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 10 | 2 | 3.91 | 0.114 | 3.40 | 0.063 |
| 50 | 2 | 17.10 | 0.123 | 16.11 | 0.082 |
| 100 | 2 | 33.19 | 0.149 | 32.33 | 0.107 |
| 500 | 2 | 162.59 | 0.329 | 160.21 | 0.274 |

Host time covers input, motion and scene construction. Total time also includes command encoding, submission and batched waits. The [GPU parity test](../tests/control_gpu.rs) compares a translated panel against explicit absolute coordinates at 1× and 2× scale in Classic and Enhanced. The separate lab preview checks compare 14 reference frames per optical model against 0.4.2.

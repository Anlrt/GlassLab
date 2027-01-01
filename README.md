# Glass Lab

**English** · [Русский](README.ru.md) · [Changelog](CHANGELOG.md) · [Controls guide in Russian](GUIDE.md) · [Hardware checks](Test-GlassLab-UI.md)

Glass Lab is a real-time glass renderer and interactive playground for Windows x64, built with Rust, wgpu and WGSL. Move a lens over an image, watch droplets merge, or inspect how a glass slider bends the track beneath it.

[![A moving lens, merging droplets, an expanding menu and a glass switch](docs/glass-lab.webp)](docs/glass-lab.mp4)

[Watch the full demo · MP4 · 1080p · 60 fps](docs/glass-lab.mp4) · [Compare the three optical models](docs/optics.png)

## Build and run

The desktop app and the `glass_lab` library work independently of Auralis. The app runs offline once built. Build from source during development. The first GitHub release is planned for **1.0.0**.

Install Rust 1.99 or later with the `x86_64-pc-windows-msvc` target, MSVC Build Tools and the Windows SDK with its resource compiler. Run these commands in PowerShell from the repository root.

```powershell
.\build.ps1
.\dist\GlassLab.exe
```

The first build downloads dependencies. Use `.\build.ps1 -Offline` once Cargo has cached them. The script puts the executable, SDL3, guide and licenses in `dist`. Keep `SDL3.dll` beside the executable for controller support. Without the DLL, the app falls back to XInput.

The app prefers hardware DirectX 12. To try Vulkan, set `$env:WGPU_BACKEND = 'vulkan'` in a separate PowerShell session before launching. The app renders in SDR using sRGB and the Windows Segoe UI font. The interface is currently in Russian.

[Glass materials, continuous corners and interactive lenses](docs/materials.md)

## Control Panel

Use [PanelStyle and PanelRail](docs/materials.md#control-panel-presets) to reproduce the panel in your own composition. Run `Test-GlassLab-Panel.cmd` in the Windows build for a short [hardware check](Test-GlassLab-UI.md#control-panel).

[0.6.13 timing and image checks](docs/panel-0613.md) · [Tab replay and capture commands](docs/panel-performance.md)

Open `dist\GlassPanel.exe` or run `cargo run --release --example panel`. This [interactive scene](examples/panel.rs) uses Projected glass over five wallpapers or a local PNG/JPEG dropped into the window. **Tab** reveals or hides the tiles, **W** changes the wallpaper, **M** switches between frosted and clear glass, and **T** toggles a ruby tint. Drag the title to compare backgrounds and press **R** to restore the position.

The backdrop dims as the tiles open. The brightness and sound tracks only raise a transparent lens during adjustment. Playback and device controls are simulated locally. See the [guide](GUIDE.md#control-panel) for controller mappings and capture options.

## Optical Study

[Compare 0.6.9 with 0.6.6](docs/rim-quality.md) for subpixel motion, corner quality and the GPU cost of the new lighting and refraction.

For the optional 1080p and 4K material comparison, run `dist\Test-GlassLab-Appearance.cmd`. The [test guide](Test-GlassLab-UI.md#appearance-comparison) explains the five modes, paired GPU measurements and how to interpret the ZIP.

Open `dist\GlassStudy.exe` after building or run `cargo run --release --features study-optics --example study`. Drag a slider or pull the upper bead away from the bridge. **Space** plays the loop, **G** hides guides, **V** cycles through Projected, Enhanced and the 0.6.4 reference and **R** resets the scene. [GPU measurements](docs/projected.md) cover both Windows backends. The [nested corner API](docs/materials.md#nested-corners) defines both panels.

For GPU timings use `Start-Process .\dist\GlassStudy.exe -ArgumentList '--benchmark study.csv' -Wait`. Each model redraws the same still, animation and 40 moving pairs 48 times after warm-up at 1080p and 4K. The CSV measures GPU work offscreen. CPU input, setup and display timing are excluded.

## Glass Home

In both Glass Lab and Glass Home use **C** for stronger contrast and **T** for opaque surfaces. In Glass Home, click the left stick to cycle through all four combinations. These settings are independent of motion. See [appearance preferences](docs/materials.md#appearance-preferences) for host integration.

Open `dist\GlassHome.exe` to try the [standalone home screen](examples/home.rs). Navigate the carousel with the arrow keys or a controller. Press **L** for the 1,000-item library, **F** for favorites, **A** for the demo mixer and **F11** for fullscreen. The example runs offline and keeps all changes in memory.

Drag the top selector between pages to see it refract the labels. In the mixer, adjust a slider to turn its solid handle into a lens. The [material guide](docs/materials.md) covers both controls and the optional `--quarter-backdrop` and `--half-color` settings.

[Collection API and input guide](docs/collections.md) · [Home screen](docs/home.png) · [Timing results](docs/home-performance.md)

Run `dist\GlassHome.exe --host` to see the same UI composited over an application-rendered sky. **W** changes the wallpaper, **F5** replaces the selected cover, and **F9** recreates the device while preserving selection. The example uses local procedural images and a bounded texture cache.

[Embedding and frame lifetime](docs/host.md) · [Cover textures](docs/covers.md) · [Modal focus](docs/modal.md) · [Stable keys](docs/identity.md) · [Semantic actions](docs/semantics.md)

## Try the controls

Open `dist\GlassControls.exe` to try the [standalone settings panel](examples/controls.rs). Change its depth, blur, wallpaper, light angle and dispersion. The controls affect the example only. Use the pointer, arrow keys or a gamepad D-pad. Enter or the south button confirms a choice. Escape or the east button cancels a drag. **Reduce motion** removes interpolation without changing the other values.

[Build your own panel](docs/controls.md) · [Layout and motion](docs/layout.md) · [Input routing](docs/controls.md#routing-a-changing-panel) · [Control benchmark](docs/controls.md#control-benchmark)

### Custom surfaces

Use [`Surface`](docs/controls.md#custom-surfaces) for a custom icon, label or group. Change the material or turn off the lens while keeping focus and presses. The inspector uses flat surfaces for Reset and Save. Both act on release inside the button.

The [drawing-only example](examples/surfaces.rs) renders a small playback panel with a circular lens, a tinted progress display and a flat button.

```powershell
cargo run --release --no-default-features --features drawing --example surfaces -- surfaces.png
```

## Try the scenes

| Key | Scene | What to try |
| --- | --- | --- |
| **1** | Lens | Press **F** to find the grid. Drag the lens diagonally and look for color separation along the rim. |
| **2** | Merge | Bring the droplets together slowly, then pull them apart to see the bridge break. |
| **3** | Menu | Hover over a row, then move outside the list. The lens fades where you leave it. The current background keeps its mint label and checkmark. Use **↑** and **↓** to focus a row and **Enter** to apply it. |
| **4** | Switch | Drag the glass knob across the track and reverse direction midway. |
| **5** | Quick Settings | Toggle the Wi-Fi, Bluetooth and HDR capsules. Drag the brightness and volume handles. Click the chevron beside volume to reveal three app sliders. Gamepad navigation moves a glass highlight between controls. |
| **6** | Layers | Drag the slider or use **← / →**. Change the live backdrop with **↑ / ↓** or **F**. **Tab** hides the lab controls while keeping the glass deck interactive. |

Press **Space** to start a demo, **P** to pause and `.` to advance by 1/60 of a second. Press **V** or **Start/Menu** to cycle through Projected, Enhanced and Classic on the same frame. **Tab** hides the controls, **L** simplifies their rendering and **M** switches between clear and frosted glass. Drop a PNG or JPEG into the window to try your own background.

Drag the selected scene tab or the active material segment. The lens expands and turns clear. Only the parts of icons and letters under the lens turn mint. Stop or reverse the drag to see the glass recoil. Release to select the nearest option. A quick click keeps the lens inside the track. The material panel previews the blend while you drag.

Quick Settings simulates system controls. Glass Lab leaves Windows settings unchanged. It can render over a texture supplied by an application. It does not capture other windows or output HDR. Layer count and achievable frame rate depend on the target GPU and display.

## Use the Rust library

For settings screens, [Rust forms](docs/forms.md) provide typed bindings, automatic layout and chained modifiers. Run the [smallest example](examples/form.rs) with `cargo run --no-default-features --example form`.

Start with the [declarative UI guide](docs/declarative.md) and [minimal host](examples/declarative.rs). The application stores committed values. Glass Lab retains capture, focus and spring motion under stable keys. Run `cargo run --no-default-features --example declarative` to try the host loop without a window or graphics device.

For a project next to the `GlassLab` directory, add this dependency to `Cargo.toml`.

```toml
[dependencies]
glass-lab = { path = "../GlassLab", default-features = false, features = ["drawing"] }
```

| Features | Available components |
| --- | --- |
| No default features | [Declarative UI](docs/declarative.md), controls, layout, input routing, material profiles (`Profile`), [`SegmentedMotion`](src/segment.rs), [transitions](src/transition.rs), [motion](src/fluid.rs), [optics](src/optics.rs) and a re-export of `wgpu` |
| `drawing` | `view::Composition`, `view::Compositor`, `view::Renderer`, `view::Studio`, canvas, text and PNG capture |
| `desktop` (default) | `drawing` plus the winit desktop app and Windows resources. SDL3 and XInput handling live in the app. |

### Interactive controls

`Ui` accepts eight control types from `glass_lab::controls` through `Node::new`. These are `GlassSwitch`, `GlassSlider`, `Slider`, `SegmentedControl`, `GlassButton`, `Surface`, `GlassMenu` and `GlassTile`. Use `GlassPanel` as a container. The host forwards events and can delegate focus traversal to `Ui`. Enable `drawing` for `Ui::paint` or the explicit `Paint` and `paint_controls` APIs. Both paths batch independent controls into shared optical passes.

```powershell
cargo run --release --example controls
cargo run --release --no-default-features --features drawing --example controls -- --preview controls.png
```

### Apply a material

A [JSON profile](docs/material.json) stores one material using schema version 1. The reader limits file size and validates each numeric field. Save a profile with **S** or drag a JSON file into the app to load it.

```rust
use glass_lab::{
    Profile,
    optics::{Glass, Rect, Scene},
};

fn insert_lens(scene: &mut Scene, path: &std::path::Path) -> std::io::Result<()> {
    let profile = Profile::read(std::fs::File::open(path)?)?;
    let lens = Glass::new(Rect::new(72., 40., 144., 144.));
    scene.add(lens.material(profile.material()));
    Ok(())
}
```

### Animate a control

Keep one `Droplet::default()` per control. On pointer down, use `set_grip` to specify the grab point relative to the center in units of half the width and height. Pass the original bounds, elapsed seconds, velocity in logical points per second and pressure from 0 to 1. On release, set pressure to 0 and keep updating until the motion settles.

```rust
use glass_lab::{fluid::Droplet, optics::{Glass, Rect, Vec2}};

fn update(drop: &mut Droplet, rect: Rect, dt: f32, velocity: Vec2, pressure: f32)
    -> (Glass, bool)
{
    let size = Vec2::new(rect.width, rect.height);
    let moving = drop.step(dt, size, velocity, pressure);
    (drop.apply(Glass::new(rect)), moving)
}
```

Use the returned shape for both drawing and `Glass::contains`. The boolean indicates whether the deformation needs another frame. For merging drops use `fluid::Cluster`. Set inertia, damping and press strength via `fluid::MotionProfile` in your application. These settings are independent of `material.json`.

### Expand a button into a panel

Keep a `Transition::default()` and a `MotionGroup::<3>::default()` between frames. Call `state.set(true)` to open and `state.set(false)` to close, even during a transition. Advance both once per simulation step. Velocity is the drag velocity of the panel anchor in points per second. For a fixed anchor use `Vec2::ZERO`.

```rust
use glass_lab::{MotionGroup, Transition, optics::{Glass, Rect, Vec2}};

fn update_menu(
    state: &mut Transition, rows: &mut MotionGroup<3>,
    dt: f32, velocity: Vec2, button: Rect, panel: Rect,
) -> (Glass, [Vec2; 3], bool) {
    let mut redraw = state.advance(dt);
    redraw |= rows.advance(dt, state, velocity);
    let glass = state.morph(button, panel, 28., 24.).glass();
    let poses = rows.sample(state, panel.center() - button.center());
    let centers = std::array::from_fn(|i| {
        let y = (i as f32 - 1.) * glass.rect.height * 0.28;
        poses[i].position(&glass, Vec2::Y * y)
    });
    (glass, centers, redraw)
}
```

Use the same centers to position the row contents and pointer targets. Each `ContentMotion` also provides scale, opacity, bend and softness for `Canvas::morph_text`. Tune the timing with `TransitionProfile`. The original `Reveal` name remains available. See the [interactive menu](src/bin/lab/menu.rs) for a complete example.

### Choose an optical model

`Studio` and `Renderer` expose `optical_model()` and `set_optical_model(model)`. The default is `glass_lab::view::OpticalModel::Projected`. Pass `OpticalModel::Enhanced` for the previous model or `OpticalModel::Classic` for the 0.3.0 response.

The renderer prepares the pipelines at startup and runs only the selected one per pass. Switching refreshes retained layers and their blur while keeping the original background. The switch requires no extra full-size textures. The app remembers the selection for the current session and keeps it separate from the material profile.

### Add glass to your render loop

Create one `Compositor::new(device, format)?` per output and keep it across frames. Draw your background first, then call this function with the same encoder. The application submits and presents the result. The [standalone example](examples/composition.rs) renders a frame without a window or the desktop feature.

```powershell
cargo run --release --no-default-features --features drawing --example composition -- frame.png
```

```rust
use glass_lab::{
    optics::{Glass, Rect},
    view::{Backdrop, Composition, Compositor, Ink},
    wgpu::{CommandEncoder, Queue, TextureView},
};

fn encode_ui(
    glass: &mut Compositor, queue: &Queue, encoder: &mut CommandEncoder,
    source: &TextureView, target: &TextureView,
) -> Result<(), glass_lab::view::ComposeError> {
    let mut scene = Composition::new((1920, 1080), 1.0);
    scene.root().surface(Glass::new(Rect::new(560., 330., 800., 420.)), |panel| {
        panel.content(|c| c.fill(Rect::new(130., 160., 540., 16.), 8., Ink(0x54dbc7, 1.)));
        panel.glass(Glass::new(Rect::new(380., 140., 80., 56.)));
        panel.content(|c| c.text("60 %", [480., 168.], 22., Ink(0xffffff, 1.), true, 0.));
    });
    glass.encode(queue, encoder, Backdrop::dynamic(source), target, scene.drawing())
}
```

Coordinates inside `surface` are relative to its top-left. The panel and track form the first layer. The thumb refracts them, and the final text stays sharp. For static backgrounds, pass `Backdrop::versioned(source, revision)` and change the revision when the pixels change. See [integration and caching](docs/composition.md) for view requirements, fonts and recovery.

### Set up layers manually

`Studio::new` loads Segoe UI on Windows. To supply your own fonts, pass the bytes of a regular and a semibold face as two `Vec<u8>` values to `Studio::with_fonts(device, format, regular, semibold)`. This skips system font lookup.

The first layer combines `scene` and `underlay`. The second combines `accents` and `ink`. Use `push_layer()` to add further layers. All glass in a layer samples the same source. Flat graphics are drawn over that glass and become part of the next layer’s source.

```rust
use glass_lab::{
    optics::{Glass, Rect},
    view::{Drawing, Gpu, Ink, Studio},
    wgpu::TextureView,
};

fn render(studio: &mut Studio, gpu: &Gpu, src: &TextureView, out: &TextureView) {
    let mut frame = Drawing::new((1920, 1080), 1.0, 0);
    frame.scene.add(Glass::new(Rect::new(560., 330., 800., 420.)));
    frame.underlay.fill(Rect::new(690., 490., 540., 16.), 8., Ink(0x54dbc7, 1.));
    frame.accents.add(Glass::new(Rect::new(940., 470., 80., 56.)));
    frame.ink.text("60 %", [1040., 498.], 22., Ink(0xffffff, 1.), true, 0.);
    let popup = frame.push_layer();
    popup.scene.add(Glass::new(Rect::new(970., 426., 210., 144.)));
    popup.ink.text("Mixer", [995., 455.], 20., Ink(0xffffff, 1.), true, 0.);
    studio.draw_over(gpu, out, &frame, src, true);
}
```

Pass a separate, opaque, filterable, single-sample 2D texture as the source. It must match the frame dimensions in physical pixels and have `TEXTURE_BINDING` usage. The output needs `RENDER_ATTACHMENT` usage and the format passed to `Studio::new`.

- `Studio::draw_over` detects a new source view. Pass `true` as the last argument when writing new content to an existing texture, or `false` for unchanged content. With `Renderer`, set `Frame::content_changed` accordingly.
- `Studio::draw` uses the built-in or imported background and submits the frame. Use `Studio::encode` or `Studio::encode_over` to record commands into your own encoder. Call `Queue::submit` before encoding another frame with the same `Studio`.
- Call `release_targets()` on `Studio` or `Renderer` to free size-dependent resources. The next draw rebuilds them.

## Test and benchmark

[0.3.4 measurements and rendering trade-offs](docs/performance-0.3.4.md)

Run in PowerShell from the repository root after building. Graphics tests marked `ignored` require a GPU. Use a fresh directory for each set of results.

```powershell
cargo test --release --locked
cargo test --release --locked --all-features -- --include-ignored
cargo clippy --release --locked --all-features --all-targets -- -D warnings
$exe = (Get-Item .\dist\GlassLab.exe).FullName
foreach ($case in '--preview target/check','--smoke target/check/Merge.png','--bench target/timing') {
    $p = Start-Process -FilePath $exe -ArgumentList $case `
        -WorkingDirectory $PWD -WindowStyle Hidden -Wait -PassThru
    if ($p.ExitCode) { throw "Glass Lab failed ($case)" }
}
Get-Content target/timing/results.txt
```

| Command | Output |
| --- | --- |
| `--composition` | Opens the interactive Layers scene directly. |
| `--preview <dir>` | 14 PNGs and a sample JSON profile. Eleven reference images retain their layouts. `Composition.png`, `Sunset.png` and `Tide.png` show the live scene in three palettes. |
| `--sequence <dir>` | 690 frames at 1440 × 810, with a 1/60 s step and the original four-tab layout. Allow about 1 GB of disk space. |
| `--smoke [image]` | Draws a frame in a hidden window and optionally tests image import. |
| `--smoke-recovery [image]` | Also rebuilds textures, destroys the test window’s GPU device and checks that rendering resumes. |
| `--bench <dir>` | Runs six scene variants with full and simplified controls across three resolutions. |
| `--stress <dir>` | Measures object load and memory. Writes the three Layers workloads to `composition.csv` at 1080p and 4K. With GPU timestamps it also writes frame costs in `gpu.csv`, paired model timings in `optics.csv` and a separate pass breakdown in `passes.csv`. |
| `--display-test <new.csv>` | Runs a 48-second fullscreen sequence with vertical sync. Enters Layers twice and records frame intervals. |

Append `--enhanced` or `--classic` after the directory for `--preview`, `--sequence`, `--bench` or `--stress`. The comparison image and `optics.csv` always include all three models.

Scene 6 has its own test. `composition.csv` separates foreground animation, moving glass and a full update including the backdrop. Times include CPU work and one GPU wait per four frames. The median and p95 summarize batch averages. Use [the comparison script](tools/README.md) with `-Composition` to compare equal workloads.

`--stress` also writes `entry.csv`. It times the live backdrop alone on first use, after a 4×4 warmup, with a retained texture and after recreating that texture. Each sample includes a GPU wait. For visible transitions, compare data rows 29 and 41 in the display test. `first_gap_ms` and `first_encode_ms` isolate the first frame of each interval. Missing values are blank.

With in-pass timestamps, `passes.csv` splits `copy` into `backdrop-draw` and `tile-copy`. The latter includes completion of the preceding render pass. These detail rows are already included in `copy`. See the [0.4.1 measurements](docs/performance-0.4.1.md).

In `bench.csv`, scenes 1–4 match the table above. Scene 5 has two variants, `quick-settings` and `mixer`. Each configuration runs eight batches of 24 frames after warmup and waits for the GPU at the end of each batch. The report lists mean frame time and the slowest batch average. These offscreen measurements exclude presentation, vertical sync, image decoding and physical input. For display timing run `.\dist\Test-GlassLab.cmd` on the target machine. Add `--offscreen` to skip fullscreen tests.

Use [Compare-GlassLab.ps1](tools/README.md) to compare repeated offscreen runs. In `passes.csv`, each sample sums one phase across all layers of one frame. Check `active_frames` before interpreting a zero median. Hardware with encoder timestamps only reports a combined composite phase. Without timestamps the file contains just the header. Use `gpu.csv` for whole-frame comparisons because detailed markers add overhead.

## License

Glass Lab code, documentation and examples are available under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE). Both permit commercial use. Contributions use the same dual license. [Third-party components](THIRD_PARTY.md) retain their own licenses. Auralis licensing terms do not apply to standalone use of Glass Lab.

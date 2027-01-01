# Glass Lab changelog

[Русская версия](CHANGELOG.ru.md) · [Back to the README](README.md)

## 0.7.0 · Unreleased

- Embed Glass Home with [an application-owned wgpu loop](docs/host.md). Share a `Viewport` between layout and pointer input. Preserve the active card when the device is recreated.
- Draw [versioned cover textures](docs/covers.md) in clipped collections. The demo retains up to 64 images and shows vector artwork while an update is pending.
- Route inputs through [ModalStack](docs/modal.md) and restore focus after interrupted transitions, filtering or scrolling. [Semantic nodes](docs/semantics.md) expose visible cards and dialog actions to a host.
- Detect [duplicate keys](docs/identity.md) before committing a checked collection, UI or form update. Added `--host-report` for 100 and 1,000 cards on DX12 and Vulkan.

## 0.6.13

- Moved the Control Panel presets and raised slider into [PanelStyle, PanelPart and PanelRail](docs/materials.md#control-panel-presets). GlassPanel now uses them for tiles, header buttons, media and adjustment rows. Optical Study keeps its own defaults.
- Skip settled UI controls between builds and reuse valid blur levels when a lens shrinks. Repaint clear rims when a neighbouring surface changes the filter for the whole layer.
- Share the mixer's animated extent and test fusion handoffs, tint boundaries, resize and reduced motion.
- Added `Test-GlassLab-Panel.cmd` for the short hardware check. [Five paired runs](docs/panel-0613.md) include the slower 4K DX12 opening and Tab tail timings.

## 0.6.12

- Paced the Panel, Controls, Home and Study windows with FIFO. GlassPanel now ignores redundant pointer motion and key repeats, preserves the visible rebound without presenting the hidden spring tail, and releases the overlay after a second closed.
- Reused the blur pyramid when a dimmer moves glass between layers. On small targets the renderer repaints changed ink and the glass beneath it locally. At high resolutions it can restore a clean intermediate tile under a moving lens.
- Added cold-repaint checks for nested controls and [measured frame timing, memory and image parity on DX12 and Vulkan](docs/panel-performance.md).

## 0.6.11

- Added GlassPanel, an interactive Control Panel study with switchable wallpapers, clear and tinted glass, and lenses that rise on contact.
- Added a windowed replay of 32 distinct Tab presses and a separate GPU benchmark for opening, closing, repeated taps, dragging and forced redraws. Phase markers and allocator snapshots run separately from frame timing. Added deterministic transition captures for image comparisons.

## 0.6.10

- Added `Scene::set_reflection_shift` and `Composition::set_reflection_shift` to steer the reflected colour along the rim without moving the underlying artwork. Projected updates retained layers when the shift changes.
- Removed a shadow seam at the centre of a merging pair, refined the narrow specular edge and tuned the six Optical Study materials. Added GPU checks for opposing rim directions and shadow continuity.

## 0.6.9

- Filter highly compressed clear reflections along their projected path. Added a subpixel motion check and a sharpness check for shallow reflections.
- Recorded the [quality and GPU comparison with 0.6.6](docs/rim-quality.md).

## 0.6.8

- Projected now bends the sampled image towards the short axis on rounded capsule ends. The effect follows the available depth and fades on shallow or nearly circular surfaces.
- Kept silhouette coverage, hit testing, straight rails and fused distance fields independent of the new sampling direction.

## 0.6.7

- Reworked Projected lighting to give the side shadow a soft inner reflection. Dispersion also controls the colour split at the rim.
- Kept colour in curved shoulders while letting the key light wash out strong reflections on a flat top. Added GPU checks for both effects.

## 0.6.6

- Added an optional [portable material comparison](Test-GlassLab-UI.md#appearance-comparison) with five matched modes at 1080p and 4K for available Windows backends.
- Separated initialization, first draw, unchanged redraws, active frames and paired GPU timings. The ZIP reports actual graphics options and includes Home, nested slider and Quick Settings captures.

## 0.6.5

- Made Projected the default after comparing the three shaders in Optical Study. Enhanced and Classic remain selectable in the lab, reports and rendering API.
- Added directional shadow bounds, a clear-only shader path and shared spectral filtering. Projected respects finish, accessibility, tint, blur scale and optional half colour.
- Extended the GPU and screenshot comparisons to all three production models. [Measurement notes](docs/projected.md).

## 0.6.4

- Added `Glass::inset` and `Glass::outset` for nested round and continuous corners, with a shared guide in Optical Study.
- Added the interactive study, reproducible PNG and frame export, and a paired offscreen GPU benchmark for Enhanced and the experimental shader.

## 0.6.3

- Added independent contrast and transparency [preferences](docs/materials.md#appearance-preferences) for scenes, composition, controls and forms. Nested layers inherit them. Switching during a gesture preserves focus, capture and layout.
- Opaque panels and handles bypass optical sampling and blur generation. Moving selection outlines keep labels visible. Both optical models support light and dark foregrounds.
- Added **C** and **T** in the lab and Glass Home, a left stick shortcut in Home, two startup flags and report fields. Added contrast and frame restoration checks for both Windows backends.

## 0.6.2

- Applied adaptive glass to Home navigation, actions, dialogs and audio, plus the inspector, Quick Settings and Layers in the lab. Covers and type stay on the content layer.
- Added `SegmentedControl::on_glass()` and `GlassSlider::interactive()` with form builders. The slider changes from solid ink to a lens during adjustment.
- Added drag captures and optional backdrop scale and colour precision settings to [Glass Home reports](docs/home-performance.md).

## 0.6.1

- Added continuous corners and full superellipses shared by glass, vector ink, masks and hit testing.
- Added independent refraction bands, variable edge frost, colour spill, luminance response and opposing highlights to Enhanced. [Material guide and migration](docs/materials.md).
- Added interactive press and release materials to buttons, surfaces and forms. Optional quarter-size backdrop filtering and half-precision colour composition leave geometry at full precision.

## 0.6.0

- Added [virtualized collections](docs/collections.md) with stable selection, drag capture, filtering and bounded per-cell state. Nested canvas clips work with translated shapes, text and tint masks.
- Added Glass Home, an offline example with a carousel, library, favorites, audio controls and confirmation dialogs. It supports mouse, keyboard and controller input.
- Added four reference captures and six offscreen measurements per backend to the standard UI check. See [measurements and limitations](docs/home-performance.md).

## 0.5.9

- Added `--ui-review` for fixed menu reversal frames, nested fusion checks and mixer snapshots at three scales. The layout report measures value updates separately from idle frames.
- Bundled offline Windows checks for paired control timings, both optical models and device recovery. The optional full run also collects stress reports and fullscreen frame pacing in one local ZIP.

## 0.5.8

- Enhanced optics now filter red, green and blue rays at their own footprint widths on curved edges. Wide frost skips the footprint calculation. Classic retains its original shader.
- Integrated the decaying drive analytically for a moving droplet, including rapid reversals. Stationary controls settle in one integration step per frame. Changing contact and velocity still use substeps.
- Added regression checks for thin colour lines, irregular frame intervals, braking and recovery after a stall. See [measurements and limitations](docs/optics-motion.md).

## 0.5.7

- Migrated the seven Glass Controls fields to bound Rust forms. The example uses stable keys, shared layout and one-shot actions while keeping its custom painting and native input adapter.
- Preserved the v0.5.5 settings preview pixel for pixel on DX12. Pointer previews and animation frames reuse the last declaration.

## 0.5.6

- Added [Rust forms](docs/forms.md) with scoped keys, short typed bindings, controls, modifiers and nested rows, columns, overlays and spacers. Bindings borrow the model only during declaration.
- Added dynamic layout with reusable output storage and intrinsic measurement. Explicit controls, routing and fixed arrays remain available.

## 0.5.5

- Added a declarative Rust API for eight control types. `Ui` retains gestures and motion by key, separates previews from commits and cancellations, and works without desktop features.
- Migrated Glass Controls, Quick Settings, Menu, Layers, the inspector and both selector strips. A cancelled parameter drag now restores the saved value. Custom optics still use the public drawing primitives.
- Added a paired CPU comparison for 10 to 500 switches and an optional declarative path for the GPU benchmark. See the [usage guide](docs/declarative.md) and [measurements](docs/controls.md#control-benchmark).

## 0.5.4

- Added an optional input router with clipping, transformed hit areas, capture cancellation, directional focus, scopes and device-specific navigation.
- Glass Controls now routes pointer and keyboard or controller events to individual targets. Quick Settings keeps keyboard focus separate from the moving gamepad lens.

## 0.5.3

- Added keyed layout motion with reversible geometry, fading exits, immediate placement and retained child animation across reordering. The mixer and menu use the new APIs.
- Added independent, fused and shared glass groups. The layout gap, fusion distance and padding can be adjusted separately.

## 0.5.2

- Added logical rows, columns and overlays with scoped keys, bounded flexible sizes and separate input and optical bounds. Quick Settings reuses one layout for tiles, sliders, mixer disclosure and gamepad focus.
- Added CPU text measurement and single-line ellipsis using the same font faces and pixel rounding as the renderer.

## 0.5.1

- Added [`Surface`](docs/controls.md#custom-surfaces) for custom underlays, glass, foreground ink and nested content. Switching between flat, clear, frosted and custom materials preserves focus and capture.
- Shared the press response between `GlassButton` and custom surfaces. Reset and Save in the inspector now commit on release inside the button. Dragging out and releasing cancels the action.
- Added a [drawing-only example](examples/surfaces.rs) and [separate comparison modes](tools/README.md) for control costs and display intervals. New controls CSVs include adapter, driver and workload identifiers.

## 0.5.0

- Added eight [public controls](docs/controls.md) with host-driven input and animation. Shared actions support pointer capture, directional repeats, activation, cancellation and focus loss. Value changes are separate from drag previews.
- Added `paint_controls` for non-overlapping siblings and `Composition::reset` to reuse geometry and canvas buffers across frames.
- Migrated the lab switch, Layers slider, panel tiles and mixer levels. The scene tabs, material selector and background menu share public geometry and motion with the new controls.
- Added a standalone settings example with reduced motion and a shared SDL3/XInput host adapter. The library remains independent of the adapter.
- Added a 10–500 switch benchmark, translated-group pixel tests and control CSVs to the Windows test bundle.

## 0.4.2

- Quick Settings uses equal-width capsules for Wi-Fi, Bluetooth and HDR. Wi-Fi and Bluetooth show a demo network or device on a second line. Active badges are solid mint and inactive badges are frosted.
- Brightness and volume use centered tracks with icons on the left. The volume chevron reveals the mixer inline. Small slider handles in the panel, mixer and inspector use animated vector shapes.
- Slider handles align with the track ends at minimum and maximum. The fill boundary moves across the handle as the value changes, including under the clear lens in Layers.
- The Menu lens grows over the hovered row and fades in place when the pointer leaves. A mint label and checkmark identify the applied background independently of navigation.
- Gamepad focus flows between controls. Keyboard and pointer input hide the marker. Without the marker, the panel and mixer share a single upper optical plane. This changes their benchmark workload compared with 0.4.1.
- [SegmentedMotion](src/segment.rs) drives the draggable scene tabs and material selector without a window or GPU dependency. Both use the toggle’s droplet model for stretch, compression and damped rebound. Quick jumps stay inside the track. Holding the lens lifts and expands it. The material preview follows the drag before committing on release.
- `Canvas::tint_through` colors only the portions of glyphs and strokes inside a moving glass contour. The ink and optical shaders share the same deformation and use one glyph run.
- The Layers slider has a circular lens without grip marks and a thicker track that matches the toggle’s proportions. It preserves the grab point and responds to pressure. The palette lens keeps its momentum when direction changes.

## 0.4.1

- Layers prepares the live backdrop pipeline during graphics initialization and reuses it on subsequent visits. Leaving the scene releases the full-size image. Rebuilding the device also prepares the replacement pipeline.
- Large canvases can draw and transfer several disjoint regions of an intermediate layer. Dense and small layers retain a single rectangle. The optical shaders, sampling grid and paint order are unchanged.
- `--stress` adds `entry.csv` and splits the existing `copy` measurement into backdrop draws and tile transfers when supported. Reusing an output directory on a device without timestamps clears stale GPU samples.
- The display test enters Layers twice. The log now includes the first frame gap and encoding time of each interval. See the [measurements and verification](docs/performance-0.4.1.md).

## 0.4.0

- [Composition API](docs/composition.md) for applications that own their wgpu render loop. `Composition` builds glass, text and vector graphics in local coordinates. `Compositor` records them into the application's encoder, checks the frame descriptors and reuses layers when the source stays unchanged. The [example](examples/composition.rs) runs with just the `drawing` feature.
- Press **6** or launch with `--composition` for Layers. Move the glass slider over a scale and switch between three animated backgrounds. The new scene participates in device recovery, the preview gallery and the 40-second display test.
- `--stress` adds [composition measurements](docs/composition.md#performance) with and without a moving backdrop. `Compare-GlassLab.ps1 -Composition` compares similar runs. Existing benchmarks and reference layouts remain available for comparisons with 0.3.4.

## 0.3.4

- Large canvases render inner glass into a reusable tile. Rays and glyphs keep their full-resolution coordinates. The tile shrinks after sustained low use and is released on return to two layers. Smaller canvases retain alternating images to avoid extra passes.
- The vertex shader computes frost, spectral indices and normal-incidence reflectance once per vertex. Cubic reconstruction derives mip dimensions from the viewport, including odd image sizes. Both optical models retain the same filtering and dispersion.
- Stationary motion tracks skip integration. The viewer stops polling the gamepad while unfocused and samples it on focus return. Unchanged text and vector lists retain their geometry. Only the changed range of instances is uploaded.
- `--stress` adds `passes.csv` for menu and mixer diagnostics. [Compare-GlassLab.ps1](tools/README.md) compares repeated runs across backends, sizes and control modes. Profiling is optional.

## 0.3.3

- The menu button unfolds into a panel with rounded shoulders. Its three dots become the colour swatches. Reversing mid-transition keeps the current shape, content positions and momentum.
- The heading and rows have separate response times. Text bends and softens during motion, then returns to the original pixel-aligned glyphs. The glyph filter uses the existing atlas.
- A glass selection follows the pointer, arrow keys and gamepad. It refracts the swatches while labels stay above the lens. **L** switches to a flat selection. A check mark identifies the current background.
- The [transition API](src/transition.rs) exposes `Transition`, `Morph`, `MotionGroup`, `ContentMotion` and `TransitionProfile`. Existing `Reveal` calls continue to work. `Glass::world_offset` maps attachment points through the same deformation used for hit testing.

## 0.3.2

- The lens and switch respond to where you grab them. Dragging the switch by its edge preserves the grab point. Sliders react to pressure, changes of direction and release. Smaller controls settle sooner. The lens uses the same deformed shape for drawing and hit testing.
- Merging droplets transfer motion along and across the bridge. The neighbouring drop recoils when the bridge breaks. Simulation steps are bounded to keep the response consistent across frame rates.
- The new [fluid module](src/fluid.rs) exposes `Droplet`, `Cluster` and `MotionProfile` without a window or graphics device. With the `drawing` feature, `Studio::with_fonts` accepts font bytes from the host application. Both optical models still use the same WGSL shaders as 0.3.1.

## 0.3.1

- [Enhanced](src/view/enhanced.wgsl) is now the default optical model. Red, green and blue rays bend at different angles along curved edges. Reflections grow stronger at grazing angles, while magnification stays subtle in the center. [Compare both models](docs/optics.png).
- The shader computes how much of each edge pixel falls inside the shape and filters fine lines along the refracted ray. Highlights follow the light source. Shadows combine a broad penumbra with a narrow contact shadow. The model uses artist-tuned parameters and samples only the source texture.
- Press **P** to pause, then **V** or **Start/Menu** to switch between Enhanced and [Classic (0.3.0)](src/view/native.wgsl). The material inspector offers the same switch. Both models share the current profile, object positions and animation state. The selection lasts for the session.
- The [stress test](GUIDE.md#автоматическая-проверка) now records GPU timings for both models on identical frames in `optics.csv` when hardware timestamps are available.

## 0.3.0

- Press **5** for the Quick Settings demo. Its sliders, toggles and mixer run entirely inside Glass Lab. The panel uses three optical passes, or five with the mixer open.
- `Drawing::push_layer()` adds glass and flat graphics above the existing composition. A nested menu can refract text or a slider track from an earlier layer.
- The [compositor](src/view/stack.rs) uses at most two full-size intermediate textures at any depth. Geometry buffers scale with scene complexity. Layers share a glyph atlas and a text buffer. Background and upper layers have separate blur caches.
- The compositor reuses unchanged layers, limits copies to the previous layer’s bounds and blurs only regions reachable by refracted rays. It folds text-only and flat graphics layers into the preceding pass.
- `Studio::draw_over` and `Studio::encode_over` accept an application texture. The stress test compares swapping GPU textures with regenerating wallpaper. The display test logs the active monitor’s refresh rate for each interval.

## 0.2.4

- In two-pass scenes, `Studio` retains the lower layer in an existing intermediate texture. Text changes above the glass can skip that layer. Moving the lens redraws its old and new bounds, including shadows. Changes to scale, background, underlay or most of the layer trigger a full redraw. The final frame is always complete.
- Text and outlines share a pass with their glass layer. Unchanged geometry stays on the GPU. Blur pass count follows the maximum filter width in physical pixels. The wgpu allocator uses smaller blocks.
- Minimizing the window frees size-dependent textures. After device loss, Glass Lab retries device creation with a delay and retains scene, profile and input state. Restoring an imported background requires the original file at the same path.
- [Automated checks](GUIDE.md#автоматическая-проверка) cover frame times, GPU timings, memory use and loads of 10 to 500 independent objects.

## 0.2.3

- **Tab** toggles the interface once per press. Ignored repeats no longer request frames. Arrow keys still repeat.
- The FPS counter measures complete intervals between calls to `Present`. The [frame log](GUIDE.md#проверка-частоты-кадров) helps compare performance with the interface visible and hidden.
- A dedicated shader draws the background. The renderer reuses buffers for unchanged text and controls. Light blur uses two texture levels and builds more on demand.
- Glass Lab retains the intermediate texture and overlay resources for up to three seconds for quick toggling. Resizing or minimizing releases them. Library users can call `Studio::release_overlay()` directly.

## 0.2.2

- The lens, droplets and switch keep a rounded leading edge and stretch slightly at the rear. A few short, damped oscillations restore the shape after motion stops. The menu moves with less inertia. [View the merge scene](docs/merge.png).
- The [`Glass::flow`](src/optics.rs) vector gives the direction of motion and the strength of the asymmetry. Combined with `Glass::deform`, it preserves a droplet’s area. `Glass::contains` tests points against the deformed outline in logical coordinates.

## 0.2.1

- The lens magnifies less at the center. Stronger edge refraction and dispersion make the switch track bend visibly under the knob.
- Frosted glass reconstructs detail more smoothly from downsampled backgrounds. Blur reaches the menu edges. Small controls have gentler highlights, and lighting follows the pointer with a slight delay.
- The lens stretches along its motion while preserving area. Nearby droplets deform as they approach and settle after the bridge breaks. A [spring model](src/bin/lab/fluid.rs) simulates inertia.
- Drag an open menu by its title or move it with a stick. Its width, height and text follow at different speeds.

## 0.2.0

- Glass Lab gained its own Rust and WGSL renderer. The [optics module](src/optics.rs) defines shapes, materials and smoothly merging groups. The [shader](src/view/native.wgsl) computes surface slope, refraction, dispersion, background reflections, edge coverage and soft shadows. Frosted glass reuses cached, downsampled backgrounds. [Spring animations](src/motion.rs) preserve velocity when the target changes.
- Four scenes demonstrate lens refraction, droplet merging, menu text motion and distortion of a switch track under a transparent knob. **L** simplifies the controls.
- **P** pauses and resumes the simulation. Press **.** while paused to advance by 1/60 of a second.

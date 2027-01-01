# Embedding Glass Home in a wgpu application

[Русский](host.ru.md) · [Window loop](../examples/home/window.rs) · [Frame encoding](../examples/home/host.rs) · [Checks](../examples/home/host_report.rs)

Run `cargo run --release --example home -- --host` or `dist\GlassHome.exe --host`. Press **L** for the library, **F5** for a new cover, **W** for a different sky and **F9** to recreate the device. Run without `--host` for the original Studio scene. Both modes use the same Home layout, selection, controls and input routing.

For an existing Rust application, enable `drawing` with default features disabled. Use `glass_lab::wgpu` to match the library's GPU types. See the [smallest composition example](../examples/composition.rs). The `desktop` feature supplies the example window and controller integration. A host can supply fonts through `Compositor::with_fonts` instead of loading Segoe UI.

## Who owns what

| Lifetime | Application state |
| --- | --- |
| Session | Model IDs, favorites, selected card, modal state and desired artwork revisions |
| Window | Physical extent, visibility, pointer position and the event loop |
| Device and output format | Queue, pipelines, `Compositor`, [cover cache](covers.md) and host textures |
| Frame | Acquired target, encoder and drawing. The CPU drawing can reuse its storage after submission |

## Frame order

1. Skip zero-sized or occluded windows. On a resize or DPI change cancel captures in the previous coordinate space. Use `Viewport::new(pixels, dpi_scale)` for a point layout or `Viewport::fit(pixels, design_size)` for a TV layout. Home fits 1136 × 810 points to the physical target. Applying the monitor scale again would move hit regions.
2. Acquire the output **before** encoding. Step the model, fill the cache for the visible range plus overscan, then reset the composition with the viewport's pixels and scale. Convert physical cursor coordinates with `viewport.logical(position)`. Preserve fractional deltas.
3. Render the application's opaque background into a separate sampleable texture. Home renders its sky only after a size or palette change. Use `Backdrop::versioned` for known revisions and `Backdrop::dynamic` for video or continuously changing scenes.
4. Call `Compositor::encode` on the same encoder. Use single-sampled default views of the same physical extent for the source and output. The destination must be an RGBA8 or BGRA8 sRGB render attachment. Never sample it as a backdrop or cover in this pass.
5. Submit before encoding another frame with that compositor. Present the window texture exactly once. If a recorded frame is dropped before submission, invalidate unsubmitted host passes and call `release_targets()`. Queue writes to cover textures are independent of that discarded encoder.

## Input and recovery

[Stable keys](identity.md) keep selection independent of the visible slot. [ModalStack](modal.md) owns presses across transitions. Closing a dialog restores the opener or a surviving neighbor. `reveal_focused` brings a scrolled-away item back while preserving the original preferred key across filtering. [Semantic actions](semantics.md) check the visible target again before dispatch.

On blur or suspension, cancel interactions. On surface loss, reconfigure and retry. On device loss, discard the last drawing's view handles, retire the old swapchain, cache and renderer, then attach the same model to the new device. A retired device's callback cannot signal its replacement. F9 exercises this recovery path without forcing a driver failure.

## Verification

Run `GlassHome.exe --host-report host-check` for the [CSV and four screenshots](../Test-GlassLab-UI.md#glass-home). The 100- and 1,000-item trials warm the renderer before clearing the image cache. At 1440 × 810 each draws 18 cards and requests 24 including overscan. The 64-entry cache holds at most 9 MiB of image payload at 256 × 144 RGBA8. Readback and PNG encoding are outside the timing intervals.

The sample generates images synchronously only on misses. Real applications should decode off the render thread, bound outstanding requests and check the requested revision again at delivery. This example simulates delayed delivery with one pending ID.

On Windows, run `cargo test --release --example home -- --ignored --nocapture` with `WGPU_BACKEND=dx12` and again with `WGPU_BACKEND=vulkan`. The hidden window reports CPU time from acquire through the return of present over eight warm frames. This includes queue backpressure. Offscreen reports measure submission and completion separately. Neither test measures the physical display cadence.

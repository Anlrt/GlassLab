# Composing glass in a host application

[Library setup](../README.md#use-the-rust-library) · [Runnable example](../examples/composition.rs) · [Interactive scene](../src/bin/lab/showcase.rs)

Use the `drawing` feature with default features disabled. The application supplies a wgpu device, a queue, the frame textures and the command encoder. It keeps control of input, animation, scheduling and presentation. The library never needs a window handle or its own event loop.

## One frame

1. Create a [Compositor](../src/view/host.rs) once per output. Pass the target format and the application's device. `new` uses Segoe UI on Windows. `with_fonts` accepts regular and semibold font bytes instead. Keep the compositor between frames to retain pipelines, glyphs and intermediate textures.
2. Build a [Composition](../src/view/composition.rs) with the physical size in pixels and a scale in pixels per point. Place shapes and text in logical points. Reuse an unchanged composition, or rebuild it as the UI animates. To render a manually constructed `Drawing`, pass it directly.
3. Render the application's opaque background into a texture. End that pass. Choose `Backdrop::dynamic(&view)` for a new frame of video or a changing scene. For a cached background use `Backdrop::versioned(&view, revision)`. Increment the revision whenever the pixels change. Keep the same view to benefit from the cache. A new view always invalidates the source.
4. Call `compositor.encode(queue, encoder, backdrop, target, scene.drawing())?`. It writes a complete frame. Further application passes may follow. Submit the encoder before reusing this compositor. If you drop a recorded frame without submitting it, call `release_targets()` before recording the next one.
5. Present from the host, or read the result outside the render loop. The example uses `Gpu` and `Capture` to set up a standalone run and save a PNG. A host with an existing device and swap chain can skip both helpers.

## What a lens sees

| Operation | Effect on the next glass shape |
| --- | --- |
| `group(offset, …)` | Positions children relative to a new origin. No clipping or extra pass. |
| `glass(shape)` | Adjacent peers sample the same backdrop. Z order applies within their pass. |
| `fuse(spacing, z, parts)` | Joins shapes into a single refracting group using the first visible part's material. |
| `surface(shape, …)` | Children use the surface's top-left as their origin. Nested glass sees the parent surface. Collapsed surfaces skip their children. |
| `content(…)` | Adds flat shapes and text. Glass placed afterwards refracts this content. |
| `overlay(…)` | Separates overlapping glass even if there is no intervening text or drawing. Empty overlays cost nothing. |

A track drawn on a panel, a clear thumb and a label on that thumb need two optical passes. Another lens over the label needs a third. Place neighboring lenses together before painting their labels if they should share the same source. `pass_count()` counts the planned layers including the base copy. It does not measure GPU draw calls. The renderer can reuse earlier layers when only the foreground changes.

## Texture and lifetime requirements

Use default views of two distinct 2D textures on the compositor's device. Each needs one layer, one sample, one mip and the same physical dimensions as the drawing. Resolve MSAA before composition.

- The source must allow filterable float sampling and have `TEXTURE_BINDING` usage. Add `RENDER_ATTACHMENT` if your application renders into it.
- The output must match the compositor's `Rgba8UnormSrgb` or `Bgra8UnormSrgb` format and support persistent `RENDER_ATTACHMENT` writes. This path targets SDR.
- `ComposeError` reports incompatible parent descriptors, aliasing, zero dimensions and invalid scales before recording work. The host remains responsible for view overrides and device ownership. Skip minimized frames. On resize supply new views and the new physical size.
- `release_overlay()` frees upper layers. `release_targets()` also releases size-dependent targets and the retained source view. Recreate the compositor and textures when replacing a lost device or changing the output format.

## Performance

`Test-GlassLab.cmd --offscreen` runs the [composition workload](../src/bin/lab/report/composition.rs) under DX12 and Vulkan. Open `composition.csv` in each stress directory. The test records the host background and the glass into one encoder, submits once per frame and waits once per four-frame batch. It covers scene construction, CPU encoding, submission and GPU execution. It excludes readback, vertical sync and display timing.

| Case | What changes |
| --- | --- |
| `foreground` | Only the foreground indicator moves. The background and glass stay fixed. |
| `glass-motion` | Glass, track, value and indicator move above a cached background. |
| `live` | The same motion runs with a newly rendered backdrop each frame. |

After four warmup frames, each case collects up to 20 batches at a simulated 60 Hz. A one-second soft limit per case stops measurement at a batch boundary. Median and p95 describe batch averages in milliseconds per frame. Use [the comparison tool](../tools/README.md) with `-Composition` to match equal batch counts. Use the fullscreen test for presentation timing.

### Local reference

Three runs of 0.4.0 on a GeForce RTX 5070 Ti, NVIDIA 610.88, Enhanced optics. Values are medians across the three run medians in ms/frame. All cases completed 20 batches.

| API | Frame size | Foreground | Moving glass | Live |
| --- | --- | ---: | ---: | ---: |
| DX12 | 1920 × 1080 | 0.049 | 0.108 | 0.194 |
| Vulkan | 1920 × 1080 | 0.032 | 0.084 | 0.152 |
| DX12 | 3840 × 2160 | 0.064 | 0.278 | 0.482 |
| Vulkan | 3840 × 2160 | 0.062 | 0.212 | 0.421 |

The shared 0.3.4 and 0.4.0 tests ran in alternating order, three runs per build. All 104 configurations matched. No increase exceeded both 5% and 0.02 ms. Across the two backends, 1,424 pairs of reference frames had identical pixels. These captures retain the old navigation layout for comparison. The new scene has no 0.3.4 baseline. Integrated graphics and display pacing require separate measurements.

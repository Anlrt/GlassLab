# Host-provided covers

[Русский](covers.ru.md) · [Collections](collections.md) · [Glass Home](../examples/home.rs) · [GPU tests](../tests/covers_gpu.rs)

The `drawing` feature exposes `CoverCache` and `Canvas::cover`. The app chooses which artwork to load, decodes it and uploads it once to its own wgpu texture. A procedural render target works too. Glass Lab samples the supplied view directly. It never reads the artwork back or copies it into the glyph atlas.

## Drawing a card

Keep one cache per device across frames. Give each artwork a stable `u64` ID that survives scrolling, sorting and filtering. A revision identifies the pixels for that ID. A cell index is unsuitable because another item can occupy it on the next frame.

```rust
use glass_lab::{
    optics::Rect,
    view::{Canvas, CoverCache, Ink},
    wgpu::TextureView,
};

fn loaded(cache: &mut CoverCache, id: u64, revision: u64, view: &TextureView) -> bool {
    cache.insert(id, revision, view)
}

fn card(c: &mut Canvas, cache: &CoverCache, id: u64, revision: u64, rect: Rect) {
    if let Some(cover) = cache.get(id, revision) {
        c.cover(rect, 14., cover, 1.);
    } else {
        c.fill(rect, 14., Ink(0x182b48, 1.));
    }
}
```

Call `card` from `Cells::paint` to submit just the visible cards with their viewport clip. Covers use a centered aspect-fill crop, linear filtering, rounded corners in logical points and opacity in `0..=1`. Local group offsets, nested `Canvas::clipped` viewports and `tint_through` apply. Draw labels after the cover and place any optical overlay above that ink.

## Replacement and late arrivals

1. Keep the desired revision in the model. Request missing artwork outside the drawing callback. A miss returns `None` even if an older version is still resident.
2. Before uploading an asynchronous result, check the device generation, ID and requested revision against the current model. Discard outdated results **before writing to a live texture**. The cache keeps no history for evicted IDs.
3. Increase the revision when changing pixels in place or replacing a view. Repeating the same ID, revision and view is allowed. A lower resident revision request or a different view at the same revision is rejected. On success schedule a redraw and build the next frame with the new cover.
4. Submit pending commands before reusing a texture for a later frame. A cloned view refers to the same storage. If multiple IDs share mutable pixels, advance the revisions of all affected IDs.

A revision-only change with unchanged geometry and crop reuses the packed ink instances. The renderer reuses bindings by view and can restrict repainting to the changed bounds on a retained middle layer. A new crop, moving clip or different composition can require broader work. Each cover uses one draw in painter order. Consecutive ordinary ink stays batched.

## Budget and lifetime

`CoverCache::new(64, 32 * 1024 * 1024)` allows up to 64 entries and 32 MiB of pixel payload. Successful lookups and insertions refresh recency. Insertion evicts least recently used entries until both limits fit. A zero limit disables admission. An oversized or unsuitable texture is rejected without disturbing existing entries. `len()` and `bytes()` report the current cache. Each entry counts `width × height × 4` bytes, including shared views. Actual GPU allocation can differ due to alignment, other owners and queued work.

Supply the **default view** of a 2D RGBA8 or BGRA8 Unorm texture, linear or sRGB, with straight alpha, one layer, one mip, one sample and `TEXTURE_BINDING` usage. The cache checks the parent descriptor. The host must ensure a matching view, device and lifetime. Keep the destination separate from every sampled texture.

The cache retains a view handle, so the app may drop its own texture handle after upload. Never explicitly destroy a texture while it is in use. `remove(id)` and `clear()` release cache references. A drawing retains its views until reset or dropped. The renderer retains the latest prepared frame's bindings until a later frame omits them or `Compositor::release_targets()` runs. Keep the number of submitted covers and pending loads bounded as well.

On device recreation, clear the cache, reset or drop old drawings and discard the old compositor and device resources. Create a compositor for the new device and reload visible covers. The model IDs and desired revisions may survive the reset. Show placeholders until the new views arrive.

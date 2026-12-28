# Layout in logical points

The core layout API works without desktop or drawing features. An item fills available space on both axes by default. Give siblings durable local names so reordering or inserting one leaves the others' keys intact.

```rust
use glass_lab::{layout::{Align, Item, Layout, Length, Placed}, optics::Rect};

let panel = Placed::root(Rect::new(100., 40., 620., 190.));
let [tiles, volume] = Layout::column().gap(10.).padding(8.).place(
    panel, [Item::new("tiles"), Item::new("volume")],
);
let tiles = Layout::row().gap(12.).place(
    tiles, ["wifi", "bluetooth", "hdr"].map(Item::new),
);
let [track, button] = Layout::row().gap(12.).align(Align::Start, Align::Center)
    .place(volume, [
        Item::new("track").height(Length::fixed(8.)).hit_margin(6.),
        Item::new("mix").width(Length::fixed(52.)).optical_overflow(10.),
    ]);
assert_eq!(tiles[0].rect.width, tiles[1].rect.width);
assert!(track.hit.height > track.rect.height);
assert_eq!(button.key, volume.key.child("mix"));
```

- Use `local` in a drawing group at the parent origin. Use `rect`, `hit` and `visual` for absolute layout, picking and damage bounds. A shadow never expands another target. The host chooses how to clip overflow.
- Rows and columns reserve padding, gaps, fixed sizes and minimum sizes first. `Length::flex(2.)` gets two shares of the remaining space. `.limits(min, max)` returns excess to the other children. If minima cannot fit, children extend past the end. Overlays align each item separately within the same area.
- Passing a placed item as a parent scopes child keys to its path. Duplicate sibling keys trigger a debug assertion. Use unique names within each parent and keep the original identifiers for persistent storage.
- Measure a label with `studio.text_metrics().measure_text(text, size, bold, scale)`. Use its logical size in `Item::fixed`, or `ellipsize(text, size, bold, scale, width)` to fit a single line. Both use the same glyph advances and pixel rounding as Canvas. Truncation respects Unicode scalar boundaries. This API does not perform complex text shaping.
- Hosts without a renderer can provide a `MeasureText` implementation, or enable `drawing` and use `TextMetrics::with_fonts`. Missing system fonts return an error. Recalculate text sizes after a font or scale change.
- [Quick Settings](../src/bin/lab/quick.rs) caches its fixed logical grid. A volume change or a moving panel only changes paint, local motion and the absolute origin. Resize clears stale targets before the next draw.

## Matching layout changes

Keep a `KeyedMotion` in the host. Call `sync` once per layout frame with every visible key, time in seconds and a reduced-motion flag. Use immediate placement on the first frame if the screen should already be visible. Submit an empty iterator while the last items fade out. A true return value requests another frame.

```rust
use glass_lab::{KeyedMotion, Pose};

let mut motion = KeyedMotion::default();
let initial = tiles.map(|p| (p.key, Pose::new(p.local, 28.)));
motion.sync(initial, 0., true);
let mut next = initial;
next[0].1.rect.width += 8.;
let redraw = motion.sync(next, 1. / 120., false);
for (key, pose) in motion.iter() {
    let outline = pose.glass();
    let accepts_input = motion.interactive(key);
    // Apply pose.opacity to both material and ink in the host.
}
```

Changing the destination preserves velocity. Missing entries stop accepting input immediately. Their last poses remain available until opacity settles at zero. Returning a key during exit resumes its current animation. The [mixer](../src/bin/lab/quick.rs) also gates each row by the space available inside the moving sheet.

For an anchored menu use a `Transition` with `KeyedContent`. Advance the parent first, then sync the ordered child keys with the same time step and the parent's drag velocity. Reordering preserves the inertia of the label or icon. A replaced slot starts fresh. For immediate changes call `Transition::settle` and sync with reduced motion enabled.

## Choosing an optical group

Pass local boxes to `Group::glass_group`. It applies one material and corner style to the supplied boxes. Draw the foreground after the group. Children retain their own input and motion keys in all three modes.

| GlassGrouping | Geometry | Shadow |
|---|---|---|
| Independent | Separate lenses in one plane | One per lens |
| Fused { distance } | A smooth union of nearby contours. Distance controls blending in points independently of layout gaps | One combined field |
| Shared { padding } | A single surface surrounding all nonempty boxes | One around the common background |

Use separate calls for incompatible materials or distant clusters. A fused call owns its frame-local container. Never persist its ID as a control key. Use an overlay when a surface must refract the layer below it.

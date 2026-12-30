# Glass geometry and materials

[Русский](materials.ru.md) · [Control API](controls.md)

## Nested corners

```rust
use glass_lab::optics::{Corner, Glass, Rect, Shape};
let guide = Glass::new(Rect::new(20., 20., 610., 850.)).shape(Shape::Rounded(140.));
let shell = guide.outset(20., Corner::Continuous);
let content = shell.inset(20., Corner::Rounded);
```

Spacing is in logical points before deformation. The renderer uses the same derived shape for drawing and hit testing. The fit matches the straight edges and the diagonal tangent where the corner fits. A continuous corner has a different curvature from a circular guide, so the gap varies slightly between those tangents. The short side limits the extent. The [study](../examples/study/scene.rs) uses one guide radius and one spacing for both mirrored panels.

## Choosing a material

Use ordinary ink for covers and typography. Place a functional surface where the artwork continues behind it. The material needs local contrast to reveal the bend. Adding another dark fill can obscure it.

```rust
use glass_lab::{
    controls::GlassButton,
    optics::{Color, Material, Shape},
};

let action = GlassButton::new("Details")
    .shape(Shape::Continuous(24.))
    .material(Material::regular().tinted(Color::hex(0x08605c).with_alpha(0.18)))
    .interactive();
```

- `Shape::Continuous(r)` leaves straight sides between fourth-order corners. The extent is in logical points. `Shape::Superellipse(n)` fits a single curve to both dimensions, with an exponent between 2 and 8. Use 2 for an ellipse. `Canvas::fill_shape` and `outline_shape` follow the same contour as the lens, pointer and ink mask. The GPU approximates the distance near the boundary using the analytic gradient.
- `Material::regular()` is intended for controls, `panel()` for larger text surfaces and `lens()` for interactive details. `clear()` retains the previous untinted response. `interactive_with(material)` overrides the engaged lens. Keep the control across frames or give it a stable UI key. Press, drag outside, cancel and release change its appearance without moving the hit target.
- `material.refractions(Refraction::new(28., 7.), Refraction::new(6., 4.))` sets independent inner and outer depth and width in points. Zero inner width follows curvature. Zero outer width disables the outward displacement. Neither band expands the silhouette.
- Projected and Enhanced use `material.finish` to shape the transition from the edge to full frost, transfer local colour and control opposing highlights. Set `edge_frost` to a fraction and `transition` to a distance in points. `bleed` mixes in brighter colour from outside over this distance. `key` and `fill` scale the two lights. Positive `adaptation` attenuates bright areas under light ink. Negative values lift dark areas under dark ink. This is a local luminance response. The host still chooses the foreground and verifies contrast. Classic ignores the finish.
- When migrating exhaustive match arms, include both new shapes. For existing full material literals, add `finish: Default::default()` or inherit `..Material::clear()`. The saved Lab profile format is unchanged.

## Steering the reflection

```rust
use glass_lab::{optics::Vec2, view::Composition};

let mut frame = Composition::new((1920, 1080), 1.);
frame.set_reflection_shift(Vec2::new(0.72, 0.));
```

Projected samples the outside of a surface through its outer refraction band. The two coefficients scale the horizontal and vertical components of the rim tangent in units of the local reflected ray length. Positive X samples farther right at the top and farther left at the bottom. Positive Y samples farther down on the right and farther up on the left. The artwork, hit region and transmitted image stay in place.

Each component is limited to ±1. The default is zero. Set the shift after each composition reset. All current and future optical passes inherit it. Low-level callers can use `Scene::set_reflection_shift` for one pass. A material needs a nonzero outer depth and width. Classic, Enhanced, opaque surfaces and the original Study shader ignore this setting.

## Controls on a glass panel

Use `SegmentedControl::on_glass()` when the host already draws the glass track. This skips the extra dark fill so the moving lens can sample the artwork and labels. Keep the ordinary track on a bare background.

Use `GlassSlider::interactive()` for a solid handle that changes to a lens while dragging or adjusting with keys or a controller. Call `.material(...)` to customise the engaged lens. Reduced motion keeps the solid handle. Both options are also available on form builders. See [Glass Home](../examples/home.rs) for input routing and [its drawing code](../examples/home/art.rs) for layer order.

## Appearance preferences

Set the preferences once on the frame, before drawing any controls. They apply to built-in controls, declarative forms, nested groups and every optical plane created through the drawing API. Both flags default to false. Motion is independent.

```rust
use glass_lab::{optics::Appearance, view::Composition};

let mut frame = Composition::new((1280, 720), 1.);
frame.set_appearance(Appearance {
    increase_contrast: true,
    reduce_transparency: false,
});
assert!(frame.root().appearance().increase_contrast);
```

`Composition::reset` preserves these preferences. Repaint on a change and retain existing controls, keys and input routing. Recorded ink keeps the colours it was given. For manual drawing, use `Drawing::set_appearance` and add planes with `push_layer()`. Direct users of `Scene` and `Canvas` can set preferences separately. Custom painters can read `Group::appearance()` or `Canvas::appearance()`.

| Role | Intended use |
|---|---|
| `GlassRole::Surface` | Default for light text. Negative `finish.adaptation` chooses a light background for dark text. |
| `GlassRole::LightSurface` | Keep a light background when the material animates to a neutral clear lens. |
| `GlassRole::Handle` | A pale moving handle with a dark edge against the rail. |
| `GlassRole::Overlay` | A marker above existing ink. With reduced transparency, only the outline and shadow are drawn. Use `glass.overlay(strength)` for a fading marker. |

Use `glass.role(...)` on custom parts. The first visible part of a fused sheet supplies its role and material. Stronger contrast protects text by limiting the brightness range of the supporting surface. Reduced transparency uses solid fills, skips optical sampling and avoids building the blur pyramid for those sheets. Content beneath the glass still renders. Neither option changes geometry or motion.

The host reads platform settings, chooses the foreground, paints custom content and requests a redraw after a preference change. Verify real text and focus indicators on representative backgrounds. The [GPU test](../tests/appearance.rs) checks black and white ink on panels over black, white and checkerboard backgrounds. It samples the panel interior away from glyphs and edges. It cannot certify arbitrary text colours or artwork.

In Glass Home and Glass Lab use **C** and **T** or pass `--increase-contrast` and `--reduce-transparency`. Click the left stick in Glass Home to cycle through all four states. The examples keep these choices in memory for the session.

## Cost controls

Try `GlassHome.exe --quarter-backdrop --half-color --report home-options` or pass either flag separately. The CSV records the first diffuse level in `backdrop_scale` and distinguishes `half_requested` from `half_active`. Omit `--report home-options` for the interactive window.

`Studio`, `Compositor` and `Renderer` accept `set_backdrop_scale(BackdropScale::Quarter)`. The first diffuse texture is then one quarter of each source dimension instead of one half. This cuts the pixel count in the blur pyramid by about 75%. Sharp samples, geometry, ink and presentation stay at full resolution. Fine patterns can change. Restore `Half` for the default quality. Reapply the choice to a new device.

`Gpu::with_half_color` requests `wgpu::Features::SHADER_F16` if available and falls back to f32. On a host-owned device, enabling the same feature opts into the shorter type. Only final colour operations use f16. Ray coordinates, dispersion, distance fields and motion stay at full precision. The default `Gpu::new` uses f32. No performance gain is assumed. Use `cargo test --test finish -- --include-ignored --nocapture` to check the active path and compare the rendered samples.

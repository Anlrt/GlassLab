# Glass geometry and materials

[Русский](materials.ru.md) · [Control API](controls.md)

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
- Enhanced uses `material.finish` to shape the transition from the edge to full frost, transfer local colour and control opposing highlights. Set `edge_frost` to a fraction and `transition` to a distance in points. `bleed` mixes in brighter colour from outside over this distance. `key` and `fill` scale the two lights. Positive `adaptation` attenuates bright areas under light ink. Negative values lift dark areas under dark ink. This is a local luminance response. The host still chooses the foreground and verifies contrast. Classic ignores the finish.
- When migrating exhaustive match arms, include both new shapes. For existing full material literals, add `finish: Default::default()` or inherit `..Material::clear()`. The saved Lab profile format is unchanged.

## Controls on a glass panel

Use `SegmentedControl::on_glass()` when the host already draws the glass track. This skips the extra dark fill so the moving lens can sample the artwork and labels. Keep the ordinary track on a bare background.

Use `GlassSlider::interactive()` for a solid handle that changes to a lens while dragging or adjusting with keys or a controller. Call `.material(...)` to customise the engaged lens. Reduced motion keeps the solid handle. Both options are also available on form builders. See [Glass Home](../examples/home.rs) for input routing and [its drawing code](../examples/home/art.rs) for layer order.

## Cost controls

Try `GlassHome.exe --quarter-backdrop --half-color --report home-options` or pass either flag separately. The CSV records the first diffuse level in `backdrop_scale` and distinguishes `half_requested` from `half_active`. Omit `--report home-options` for the interactive window.

`Studio`, `Compositor` and `Renderer` accept `set_backdrop_scale(BackdropScale::Quarter)`. The first diffuse texture is then one quarter of each source dimension instead of one half. This cuts the pixel count in the blur pyramid by about 75%. Sharp samples, geometry, ink and presentation stay at full resolution. Fine patterns can change. Restore `Half` for the default quality. Reapply the choice to a new device.

`Gpu::with_half_color` requests `wgpu::Features::SHADER_F16` if available and falls back to f32. On a host-owned device, enabling the same feature opts into the shorter type. Only final colour operations use f16. Ray coordinates, dispersion, distance fields and motion stay at full precision. The default `Gpu::new` uses f32. No performance gain is assumed. Use `cargo test --test finish -- --include-ignored --nocapture` to check the active path and compare the rendered samples.

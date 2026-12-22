# Third-party components

Glass Lab uses a local copy of **Liquid Rust 0.2.6**, copyright 2026 al1h3n.
[Upstream project](https://github.com/al1h3n/liquid-rust) · MIT OR Apache-2.0.
The two license texts are included in vendor/liquid-rust and alongside the executable.

The supplied liquid-rust-main.zip had SHA-256
`5A7AAF413C7049DA9F88D8F0F86775ACBFC2B3094CF7ACECE18603469B163ED1`.
The native library, tests, README and license texts were retained. Examples and the web workspace were omitted. The workspace section was removed from the vendored manifest. Glass Lab modifies src/shaders/glass.wgsl with a directional reflection and an inner caustic term. This is a local modification of Liquid Rust, which is an independent implementation.

**SDL 3.4.22** for Windows x64 is included in vendor/sdl3 for gamepads.
[SDL release](https://github.com/libsdl-org/SDL/releases/tag/release-3.4.22) · zlib license, see SDL3-LICENSE.txt.
SHA-256 of SDL3.dll is `6CFFCF8ABEA2D0368AC7685E1E9BDF02A4F8D02BC33F623801F5898DE70C9AA1`.

Other Rust dependencies including wgpu, winit, ab_glyph and image are pinned in Cargo.lock. Before a public binary release, generate and review the full third-party license bundle for the target. Segoe UI is loaded locally from Windows. The font files are not included.

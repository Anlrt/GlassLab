# Third-party components

**SDL 3.4.22** for Windows x64 is included in vendor/sdl3 for gamepads.
[SDL release](https://github.com/libsdl-org/SDL/releases/tag/release-3.4.22) · zlib license, see SDL3-LICENSE.txt.
SHA-256 of SDL3.dll is `6CFFCF8ABEA2D0368AC7685E1E9BDF02A4F8D02BC33F623801F5898DE70C9AA1`.

Other Rust dependencies including wgpu, glam, winit, ab_glyph and image are pinned in Cargo.lock. Before a public binary release, generate and review the full third-party license bundle for the target. Segoe UI is loaded locally from Windows. The font files are not included.

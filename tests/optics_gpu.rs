//! Run explicitly on a Windows machine with a real adapter and Segoe UI.
#![cfg(feature = "drawing")]
use glass_lab::optics::{Glass, Material, Rect};
use glass_lab::view::{self, Capture, Drawing, Gpu, Ink, Studio};
use std::io;

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn actual_pixels_and_cache_invalidation() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, view::RGBA);
    let size = (321, 187);
    let read = |s: &mut Studio, f: &Drawing| {
        let c = Capture::new(&gpu, f.size);
        s.draw(&gpu, c.target(), f);
        c.read(&gpu)
    };
    let mut frame = Drawing::new(size, 1., 2);
    let original = read(&mut studio, &frame)?;
    assert!(original.pixels().all(|p| p[3] == 255));
    let lens = Glass::new(Rect::new(98., 32., 124., 124.));
    frame.scene.add(lens);
    let clear = read(&mut studio, &frame)?;
    let changes = clear
        .pixels()
        .zip(original.pixels())
        .filter(|(p, q)| p != q)
        .count();
    assert!(changes > 2000, "lens should distort the grid");
    assert_eq!(clear[(0, 0)], original[(0, 0)]);
    frame.scene = Default::default();
    frame.scene.add(lens.material(Material {
        frost: 18.,
        ..Material::clear()
    }));
    let matte = read(&mut studio, &frame)?;
    assert!(matte != clear);
    assert!(matte == read(&mut studio, &frame)?);
    frame.backdrop = 1;
    let changed = read(&mut studio, &frame)?;
    assert!(matte != changed);
    let fresh = read(&mut Studio::new(&gpu.device, view::RGBA), &frame)?;
    assert!(changed == fresh, "stale frost from a prior backdrop");

    frame.backdrop = 2;
    frame
        .underlay
        .fill(Rect::new(20., 91., 280., 6.), 3., Ink(0xff0011, 1.));
    let rail = read(&mut studio, &frame)?;
    frame.accents.add(lens);
    let curved = read(&mut studio, &frame)?;
    assert!(
        rail[(140, 90)] != curved[(140, 90)],
        "top layer should magnify the painted rail"
    );
    assert_eq!(rail[(20, 94)], curved[(20, 94)]);
    frame.size = (313, 205);
    let resized = read(&mut studio, &frame)?;
    assert_eq!(resized.dimensions(), frame.size);
    for i in 0..140 {
        frame.scene.add(Glass::new(Rect::new(
            (i % 16) as f32 * 15.,
            (i / 16) as f32 * 12.,
            11.,
            11.,
        )));
    }
    assert!(
        read(&mut studio, &frame)? != resized,
        "growing instance buffers must refresh bindings"
    );
    // Both paint passes share the same vertex buffer. The last visible marker
    // must survive a resize past the former limit of 8192 quads.
    for i in 0..8200 {
        frame
            .underlay
            .dot((i % 200) as f32, (i / 200) as f32, 0.5, Ink(0, 1.));
    }
    frame.ink.dot(300., 190., 4., Ink(0x00ff00, 1.));
    assert_eq!(read(&mut studio, &frame)?[(300, 190)].0, [0, 255, 0, 255]);
    Ok(())
}

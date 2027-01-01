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

    // Hide the UI, switch the wallpaper with only a lightly frosted
    // surface visible, then ask for deeper mips on the same backdrop.
    frame.backdrop = 2;
    frame.scene = Default::default();
    frame.scene.add(lens.material(Material {
        frost: 3.,
        ..Material::clear()
    }));
    let shallow = read(&mut studio, &frame)?;
    frame.scene = Default::default();
    frame.scene.add(lens.material(Material {
        frost: 18.,
        ..Material::clear()
    }));
    let restored = read(&mut studio, &frame)?;
    assert!(shallow != restored);
    assert!(
        matte == restored,
        "stale lower levels after restoring the UI"
    );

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
    // An empty frame must neither draw cached ink nor corrupt the cached
    // paint order when an identical set of controls comes back.
    let mut hidden = Drawing::new(size, 1., 2);
    hidden.scene = std::mem::take(&mut frame.scene);
    assert!(read(&mut studio, &hidden)? == matte);
    frame.scene = hidden.scene;
    assert!(read(&mut studio, &frame)? == curved);
    std::mem::swap(&mut frame.underlay, &mut frame.ink);
    let front = read(&mut studio, &frame)?;
    assert!(
        front != curved,
        "foreground must not refract under the lens"
    );
    std::mem::swap(&mut frame.underlay, &mut frame.ink);
    assert!(read(&mut studio, &frame)? == curved);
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

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn moving_ink_under_a_lens_matches_a_cold_repaint() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut cached = Studio::new(&gpu.device, view::RGBA);
    let mut reference = Studio::new(&gpu.device, view::RGBA);
    let frost = Material {
        frost: 6.,
        ..Material::clear()
    };
    // Both sides of the full-image / compact tile threshold, at odd sizes.
    for size in [(531, 347), (2051, 1281)] {
        let a = Capture::new(&gpu, size);
        let b = Capture::new(&gpu, size);
        for i in 0..14 {
            let mut frame = Drawing::new(size, 1., u32::from(i >= 10));
            let tile = Glass::new(Rect::new(54., 63., 318., 175.)).material(frost);
            if i == 6 || i == 8 {
                // Removing the dimmer moves the same glass to the base plane.
                frame.scene.add(tile);
            } else {
                let alpha = if i == 11 { 0.6 } else { 0.2 };
                frame.underlay.fill(
                    Rect::new(0., 0., size.0 as f32, size.1 as f32),
                    0.,
                    Ink(0x020614, alpha),
                );
                frame.accents.add(tile);
                let x = if i == 3 { 480. } else { 95. + 13. * i as f32 };
                frame.ink.dot(x, 132., 11., Ink(0x33ff99, 0.68));
                frame.ink.dot(175., 132., 32., Ink(0x8811ff, 0.7));
                if i == 5 {
                    frame.ink.dot(415., 124., 20., Ink(0xffffff, 1.));
                }
                frame
                    .push_layer()
                    .scene
                    .add(Glass::new(Rect::new(x - 30., 102., 60., 60.)));
            }
            if i == 9 {
                cached.release_overlay();
            }
            cached.draw(&gpu, a.target(), &frame);
            reference.release_targets();
            reference.draw(&gpu, b.target(), &frame);
            assert!(
                a.read(&gpu)? == b.read(&gpu)?,
                "stale ink at {size:?}, step {i}"
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn retained_clear_rim_tracks_the_last_frosted_peer() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut cached = Studio::new(&gpu.device, view::RGBA);
    let mut reference = Studio::new(&gpu.device, view::RGBA);
    let size = (613, 375);
    let a = Capture::new(&gpu, size);
    let b = Capture::new(&gpu, size);
    for frost in [0., 8., 0.] {
        let mut frame = Drawing::new(size, 1., 2);
        // The distant peer changes the filter used by the entire base pass.
        // The unchanged left lens sits outside its damage rectangle.
        frame.scene.add(Glass::new(Rect::new(72., 64., 156., 156.)));
        frame.scene.add(
            Glass::new(Rect::new(440., 74., 98., 98.)).material(Material {
                frost,
                ..Material::clear()
            }),
        );
        // Force a retained base image under a separate overlay.
        frame
            .accents
            .add(Glass::new(Rect::new(340., 288., 50., 50.)));
        cached.draw(&gpu, a.target(), &frame);
        reference.release_targets();
        reference.draw(&gpu, b.target(), &frame);
        assert!(
            a.read(&gpu)? == b.read(&gpu)?,
            "stale clear rim when peer frost changed to {frost}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn retained_pixels_match_full_repaint_after_edits() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut cached = Studio::new(&gpu.device, view::RGBA);
    let mut reference = Studio::new(&gpu.device, view::RGBA);
    let size = (613, 375);
    let a = Capture::new(&gpu, size);
    let b = Capture::new(&gpu, size);
    let small = Material {
        frost: 7.,
        shadow: glass_lab::optics::Shadow {
            offset_y: 4.,
            blur: 5.,
            opacity: 0.3,
        },
        ..Material::clear()
    };
    for i in 0..28 {
        let mut frame = Drawing::new(size, if i == 19 { 1.25 } else { 1. }, u32::from(i == 18));
        if i != 4 {
            frame
                .scene
                .add(Glass::new(Rect::new(72., 64., 184., 84.)).material(small));
        }
        let x = match i {
            0..=1 => 4.,
            2 => -28.,
            3 => -250.,
            5 => 537.,
            _ => 104.,
        };
        let mut tile = Glass::new(Rect::new(x, 82., 70., 70.)).material(small);
        if i == 7 {
            tile = tile.flow(glass_lab::optics::Vec2::new(0.1, 0.04));
        }
        if i == 8 {
            frame.scene.set_light_angle(45.);
        }
        if i == 9 {
            tile = tile.z(-1);
        }
        frame.scene.add(tile);
        if !matches!(i, 12..=14) {
            frame
                .underlay
                .fill(Rect::new(13., 122., 442., 9.), 4., Ink(0xc84331, 0.7));
        }
        if i != 14 && i != 15 {
            frame.accents.add(
                Glass::new(Rect::new(92., 35., 230., 132.)).material(Material {
                    frost: if i == 16 { 0. } else { 12. },
                    ..small
                }),
            );
        }
        if !matches!(i, 12..=14) {
            frame.ink.dot(94. + i as f32, 67., 8., Ink(0x33ff99, 1.));
        }
        match i {
            21 => cached.release_overlay(),
            23 => cached.release_targets(),
            _ => {}
        }
        cached.draw(&gpu, a.target(), &frame);
        reference.release_targets();
        reference.draw(&gpu, b.target(), &frame);
        let left = a.read(&gpu)?;
        let right = b.read(&gpu)?;
        assert!(left == right, "retained layer differs at step {i}");
    }
    Ok(())
}

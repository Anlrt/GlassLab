//! Optical invariants on synthetic artwork, independent of wallpaper and fonts.
#![cfg(feature = "drawing")]

use glass_lab::Profile;
use glass_lab::optics::{Color, Glass, Material, Rect, Vec2};
use glass_lab::view::{self, Capture, Drawing, Gpu, Ink, Studio};
use std::io;

const SIZE: (u32, u32) = (320, 320);

fn backdrop() -> Drawing {
    let mut frame = Drawing::new(SIZE, 1., 0);
    frame
        .underlay
        .fill(Rect::new(0., 0., 320., 320.), 0., Ink(0x141414, 1.));
    frame
}

fn stripes(dispersion: f32) -> Drawing {
    let mut frame = backdrop();
    for x in (0..320).step_by(16) {
        frame
            .underlay
            .fill(Rect::new(x as f32, 0., 8., 320.), 0., Ink(0xffffff, 1.));
    }
    let material = Material {
        dispersion,
        specular: 0.,
        ..Profile::default().material()
    };
    frame
        .accents
        .add(Glass::new(Rect::new(40., 40., 240., 240.)).material(material));
    frame
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn native_material_response() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, view::RGBA);
    let capture = Capture::new(&gpu, SIZE);
    let mut render = |frame: &Drawing| {
        studio.draw(&gpu, capture.target(), frame);
        capture.read(&gpu)
    };

    // Compare channel separation across an annulus, allowing for small
    // lighting tints and driver-specific rounding at individual texels.
    let neutral = render(&stripes(0.))?;
    let dispersed = render(&stripes(1.))?;
    let mut fringe = 0;
    for (x, y, pixel) in dispersed.enumerate_pixels() {
        let r2 = (x as f32 - 159.5).powi(2) + (y as f32 - 159.5).powi(2);
        let split = pixel[0].abs_diff(pixel[2]);
        if r2 < 60. * 60. {
            assert!(split < 12, "color leak in center at {x},{y}: {split}");
        } else if (10000.0..14400.0).contains(&r2) {
            let base = neutral[(x, y)].0;
            assert!(base[0].abs_diff(base[2]) < 16, "zero dispersion at {x},{y}");
            if split > 45 {
                fringe += 1;
            }
        }
    }
    assert!(fringe > 500, "only {fringe} colored rim pixels");

    // The bright stripe starting 48 px right of center should move out
    // slightly, without the center acting like a strong magnifying glass.
    let edge = (202..216).find(|&x| neutral[(x, 160)][1] > 128);
    assert!(matches!(edge, Some(209..=213)), "stripe edge: {edge:?}");

    // A vertical scan of the switch crosses the rail, a dark gap, and a
    // reversed image of the rail inside the top and bottom glass edges.
    let mut switch = backdrop();
    switch
        .underlay
        .fill(Rect::new(-47., 86., 414., 148.), 74., Ink(0xffffff, 1.));
    switch
        .accents
        .add(Glass::new(Rect::new(46., 61., 228., 198.)).material(Profile::default().material()));
    let image = render(&switch)?;
    assert!(image[(160, 160)][1] > 220);
    for top in [true, false] {
        let scan = |d: u32| image[(160, if top { 61 + d } else { 258 - d })][1];
        let return_ray = (0..5).map(scan).max().unwrap();
        let gap = (6..18).map(scan).min().unwrap();
        assert!(
            return_ray > 150 && gap < 95,
            "rail reflection: {return_ray}, gap: {gap}"
        );
    }

    // Sweep the light across a small thumb. Bound both the brightest
    // highlight and the change at a fixed pixel as the pointer moves.
    let mut thumb = backdrop();
    thumb.accents.add(
        Glass::new(Rect::new(144., 149., 32., 22.)).material(Material {
            depth: 7.,
            specular: 0.54,
            ..Material::clear()
        }),
    );
    thumb.accents.set_light_angle(-90.);
    let first = render(&thumb)?;
    thumb.accents.set_light_angle(45.);
    let second = render(&thumb)?;
    let mut peak = 0;
    let mut change = 0;
    for (a, b) in first.pixels().zip(second.pixels()) {
        peak = peak.max(a[1]).max(b[1]);
        change = change.max(a[1].abs_diff(b[1]));
    }
    assert!(
        peak < 135 && change < 50,
        "thumb peak: {peak}, change: {change}"
    );

    // Opaque test material isolates subpixel coverage from the lighting.
    // A very small gap still needs two distinct edges before the neck forms.
    let white = Material {
        tint: Some(Color::hex(0xffffff)),
        specular: 0.,
        ..Material::clear()
    };
    for (offset, connected) in [(62.1, false), (61.9, true)] {
        let mut pair = backdrop();
        let group = pair.accents.add_container(24., 0);
        for x in [160. - offset, 160. + offset] {
            let rect = Rect::centered(Vec2::new(x, 160.), Vec2::splat(112.));
            pair.accents
                .add(Glass::new(rect).material(white).container(group));
        }
        let image = render(&pair)?;
        for x in [159, 160] {
            let value = image[(x, 160)][1];
            assert!(
                if connected { value > 230 } else { value < 50 },
                "gap: {value}"
            );
        }
        for x in [157, 162] {
            assert!(image[(x, 160)][1] > 230, "soft edge at {x}");
        }
    }

    // The deformation sampled by the shader must agree with the hit test
    // even outside the original horizontal and vertical extents.
    let mut diagonal = backdrop();
    diagonal.accents.add(
        Glass::new(Rect::new(72., 72., 176., 176.))
            .material(white)
            .deform(Vec2::new(0.18, 0.18)),
    );
    let shape = render(&diagonal)?;
    assert!(shape[(255, 197)][1] > 230);
    assert!(shape[(197, 80)][1] < 50);

    // Sample the shoulders and both tips after reversing the direction of
    // a diagonal flick. Check the same logical shape at non-integer DPI.
    for sign in [-1., 1.] {
        let mut scene = backdrop();
        scene.scale = 1.25;
        let center = Vec2::splat(128.);
        let drop = Glass::new(Rect::centered(center, Vec2::splat(150.)))
            .material(white)
            .deform(Vec2::new(0., 0.1))
            .flow(Vec2::ONE.normalize() * (sign * 0.19));
        scene.accents.add(drop);
        let image = render(&scene)?;
        for y in (40..280).step_by(2) {
            for x in (40..280).step_by(2) {
                let p = (Vec2::new(x as f32, y as f32) + Vec2::splat(0.5)) / scene.scale;
                let d = drop.local_offset(p - center).length() - 75.;
                if d.abs() > 1. {
                    assert_eq!(image[(x, y)][1] > 128, drop.contains(p), "pixel {x},{y}");
                }
            }
        }
    }
    Ok(())
}

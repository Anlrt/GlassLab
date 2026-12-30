//! Compare the bounded compositor against full repaints into distinct textures.
#![cfg(feature = "drawing")]
use glass_lab::optics::{Glass, Material, Rect, Shadow, Vec2};
use glass_lab::view::{self, Capture, Drawing, Gpu, Ink, Size, Studio};
use glass_lab::wgpu::*;
use std::io;

fn surface(gpu: &Gpu, size: Size) -> TextureView {
    gpu.device
        .create_texture(&TextureDescriptor {
            label: Some("Stack reference"),
            size: Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: view::RGBA,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

fn picture(size: Size, depth: usize, edit: usize) -> Drawing {
    let mut f = Drawing::new(size, if edit == 9 { 1.15 } else { 1. }, 2);
    for i in 0..depth {
        let (scene, ink) = match i {
            0 => (&mut f.scene, &mut f.underlay),
            1 => (&mut f.accents, &mut f.ink),
            _ => {
                let plane = f.push_layer();
                (&mut plane.scene, &mut plane.ink)
            }
        };
        let x = 70. + (i % 5) as f32 * 23. + if edit == i + 1 { 38. } else { 0. };
        let mat = Material {
            frost: if i % 3 == 2 { 0. } else { 8. + i as f32 },
            shadow: Shadow {
                offset_y: 1.,
                blur: 4.,
                opacity: 0.24,
            },
            ..Material::clear()
        };
        if !(edit == 10 && i == 2) {
            scene.add(Glass::new(Rect::new(x, 58., 110., 110.)).material(mat));
        }
        ink.line([x, 102.], [x + 71., 170.], 3., Ink(0xc189fe, 0.8));
        ink.reveal_text("Стекло", [x + 2., 194.], 17., Ink(0xffcc88, 1.), 1.1, 0.3);
        if i == 2 && edit != 11 {
            ink.dot(380., 17., 5., Ink(0x44aacc, 1.));
        }
    }
    f
}

// A deliberately slow reference. Each upper plane samples a complete copy
// of the previous image, without sharing any scratch pixels across passes.
fn full(gpu: &Gpu, studio: &mut Studio, out: &Capture, mut f: Drawing, source: &TextureView) {
    let mut planes = std::mem::take(&mut f.layers);
    planes.insert(
        0,
        view::OpticalLayer {
            scene: std::mem::take(&mut f.accents),
            ink: std::mem::take(&mut f.ink),
        },
    );
    let mut input = surface(gpu, f.size);
    studio.draw_over(gpu, &input, &f, source, true);
    let n = planes.len();
    for (i, plane) in planes.into_iter().enumerate() {
        let mut next = Drawing::new(f.size, f.scale, 0);
        next.accents = plane.scene;
        // Force full mip construction in the reference. The quad bounds
        // reach both corners but the shapes and their shadows are invisible.
        if !next.accents.is_empty() {
            let marker = Material {
                shadow: Shadow {
                    offset_y: 0.,
                    blur: 12.,
                    opacity: 0.,
                },
                ..Material::clear()
            };
            for (x, y) in [
                (-8., -8.),
                (
                    f.size.0 as f32 / f.scale + 5.,
                    f.size.1 as f32 / f.scale + 5.,
                ),
            ] {
                next.accents
                    .add(Glass::new(Rect::new(x, y, 2., 2.)).material(marker));
            }
        }
        next.ink = plane.ink;
        let output = if i + 1 == n {
            out.target().clone()
        } else {
            surface(gpu, f.size)
        };
        studio.draw_over(gpu, &output, &next, &input, true);
        input = output;
    }
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn deep_stack_matches_separate_passes() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut cached = Studio::new(&gpu.device, view::RGBA);
    let mut reference = Studio::new(&gpu.device, view::RGBA);
    for size in [(413, 245), (411, 277)] {
        let a = Capture::new(&gpu, size);
        let b = Capture::new(&gpu, size);
        let sources = [surface(&gpu, size), surface(&gpu, size)];
        for (i, view) in sources.iter().enumerate() {
            reference.draw(&gpu, view, &Drawing::new(size, 1., i as u32));
        }
        for (step, (depth, edit)) in [
            (3, 0),
            (6, 0),
            (6, 0),
            (6, 6),
            (6, 5),
            (6, 3),
            (6, 1),
            (6, 0),
            (6, 10),
            (6, 11),
            (6, 9),
            (2, 0),
            (4, 0),
            (12, 0),
            (12, 0),
            (12, 0),
            (12, 0),
            (12, 0),
        ]
        .into_iter()
        .enumerate()
        {
            let source = &sources[usize::from(step >= 14)];
            let dirty = step == 15;
            if dirty {
                reference.draw(&gpu, source, &Drawing::new(size, 1., 2));
            }
            if step == 16 {
                cached.release_overlay();
            }
            if step == 17 {
                cached.release_targets();
            }
            cached.draw_over(&gpu, a.target(), &picture(size, depth, edit), source, dirty);
            full(&gpu, &mut reference, &b, picture(size, depth, edit), source);
            let actual = a.read(&gpu)?;
            let expected = b.read(&gpu)?;
            let diff = actual
                .enumerate_pixels()
                .find(|&(x, y, p)| *p != expected[(x, y)]);
            assert!(
                diff.is_none(),
                "size={size:?} step={step} depth={depth} first difference {diff:?}"
            );
        }
        let f = picture(size, 6, 0);
        cached.draw(&gpu, a.target(), &f);
        reference.draw(&gpu, b.target(), &f);
        assert!(
            a.read(&gpu)? == b.read(&gpu)?,
            "external to built-in background"
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn moving_tile_matches_full_source_at_odd_edges() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut cached = Studio::new(&gpu.device, view::RGBA);
    let mut reference = Studio::new(&gpu.device, view::RGBA);
    let size = (2049, 1301);
    let a = Capture::new(&gpu, size);
    let b = Capture::new(&gpu, size);
    let source = surface(&gpu, size);
    reference.draw(&gpu, &source, &Drawing::new(size, 1., 2));
    for model in [
        view::OpticalModel::Projected,
        view::OpticalModel::Enhanced,
        view::OpticalModel::Classic,
    ] {
        cached.set_optical_model(model);
        reference.set_optical_model(model);
        for (x, y, width, frost) in [
            (409.25, 318.25, 72., 0.),
            (650.75, 4.25, 399., 0.),
            (1977.5, 1242.5, 73., 0.),
            (-18.25, -7.5, 73., 0.),
            (1100.25, 122.25, 72., 0.7),
            (630.75, 542.5, 81., 8.),
        ] {
            let frame = || {
                let mut f = Drawing::new(size, 1., 2);
                f.underlay
                    .line([0., 0.], [2048., 1300.], 2., Ink(0xff6027, 1.));
                let mat = Material {
                    frost,
                    dispersion: 1.,
                    ..Material::clear()
                };
                f.accents
                    .add(Glass::new(Rect::new(x, y, width, 78.)).material(mat));
                // Alternate dense and sparse copies. Include overlapping peers
                // and clipped shadows while reusing the same scratch texture.
                if y > 100. {
                    for (left, top) in [(12.5, 1100.5), (46., 1110.), (2015., -4.25)] {
                        f.accents
                            .add(Glass::new(Rect::new(left, top, 89., 78.)).material(mat));
                    }
                }
                f.ink.dot(26., 510., 7., Ink(0xff0000, 0.9));
                f.push_layer()
                    .scene
                    .add(Glass::new(Rect::new(12., 500., 55., 55.)));
                f
            };
            cached.draw_over(&gpu, a.target(), &frame(), &source, false);
            full(&gpu, &mut reference, &b, frame(), &source);
            let actual = a.read(&gpu)?;
            let expected = b.read(&gpu)?;
            let mismatch = actual
                .enumerate_pixels()
                .find(|&(i, j, p)| *p != expected[(i, j)]);
            assert!(mismatch.is_none(), "{model:?} ({x},{y}) {mismatch:?}");
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn contour_tint_splits_one_glyph_and_a_stroke_without_rebuilding_their_geometry() -> io::Result<()>
{
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, view::RGBA);
    let size = (315, 145);
    let out = Capture::new(&gpu, size);
    let red = Ink(0xff0000, 1.);
    let green = Ink(0x00ff00, 1.);
    // Keep the text, drawing order and backdrop fixed. Only the mask moves
    // across a single large glyph in the retained base plane.
    for (x, scale) in [(85., 1.5), (35., 1.5), (85., 1.5), (83., 1.25)] {
        let mut f = Drawing::new(size, scale, 0);
        let lens = Glass::new(Rect::new(x, 3., 90., 84.))
            .deform(Vec2::new(0.06, 0.02))
            .flow(Vec2::new(0.17, 0.));
        f.underlay
            .fill(Rect::new(0., 0., 260., 120.), 0., Ink(0, 1.));
        f.underlay.tint_through(&lens, green, |c| {
            c.text("W", [80., 32.], 52., red, true, 0.5);
            c.line([10., 69.], [180., 69.], 6., red);
        });
        f.underlay.dot(115., 45., 3., red);
        f.accents.add(Glass::new(Rect::new(189., 2., 12., 12.)));
        studio.draw(&gpu, out.target(), &f);
        let image = out.read(&gpu)?;
        let mut counts = [[0u32; 2]; 2];
        for (u, v, pixel) in image.enumerate_pixels() {
            let p = (Vec2::new(u as f32, v as f32) + 0.5) / scale;
            if p.x > 170. || pixel[0].max(pixel[1]) < 100 {
                continue;
            }
            if p.distance(Vec2::new(115., 45.)) < 4. {
                assert_eq!(pixel[1], 0, "tint leaked past its scope");
                continue;
            }
            let inside = lens.contains(p);
            if pixel[0].abs_diff(pixel[1]) > 4 {
                assert_eq!(pixel[1] > pixel[0], inside, "wrong ink at {p:?}");
            }
            counts[usize::from(p.y > 60.)][usize::from(inside)] += 1;
        }
        assert!(counts[1].iter().all(|n| *n > 40));
        if x > 80. {
            assert!(counts[0].iter().all(|n| *n > 40), "{counts:?}");
        } else {
            assert_eq!(counts[0][0], 0);
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn moving_text_softens_and_returns_to_the_exact_static_pixels() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, view::RGBA);
    let size = (620, 104);
    let out = Capture::new(&gpu, size);
    let mut render = |softness: Option<f32>| {
        let mut f = Drawing::new(size, 1.5, 0);
        f.underlay
            .fill(Rect::new(0., 0., 500., 100.), 0., Ink(0, 1.));
        let color = Ink(0xffffff, 1.);
        let at = [15.25, 30.75];
        let label = "Меню • Glass Lab";
        if let Some(s) = softness {
            f.ink.morph_text(label, at, 25., color, 1., 0., s);
        } else {
            f.ink.text(label, at, 25., color, true, 0.);
        }
        studio.draw(&gpu, out.target(), &f);
        out.read(&gpu)
    };
    let original = render(None)?;
    let moving = render(Some(1.))?;
    let restored = render(Some(0.))?;
    assert_eq!(original.as_raw(), restored.as_raw());
    let difference = original
        .pixels()
        .zip(moving.pixels())
        .filter(|(a, b)| a[0].abs_diff(b[0]) > 8)
        .count();
    assert!(difference > 200);
    for (x, y, p) in moving.enumerate_pixels() {
        if !(12..435).contains(&x) || !(9..90).contains(&y) {
            assert_eq!(p[0], 0);
        }
    }
    Ok(())
}

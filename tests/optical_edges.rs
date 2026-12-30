//! Clear switch edges and optical model changes over retained artwork.
#![cfg(feature = "drawing")]

use glass_lab::optics::{Glass, Material, Rect, Refraction, Shadow, Vec2};
use glass_lab::view::{self, Capture, Drawing, Gpu, Ink, OpticalModel, Studio};
use std::io;

fn artwork(scale: f32, stripes: bool) -> Drawing {
    let size = ((192. * scale) as u32, (120. * scale) as u32);
    let mut frame = Drawing::new(size, scale, 0);
    frame
        .underlay
        .fill(Rect::new(0., 0., 192., 120.), 0., Ink(0x181818, 1.));
    if stripes {
        for x in (0..192).step_by(16) {
            frame
                .underlay
                .fill(Rect::new(x as f32, 0., 8., 120.), 0., Ink(0xe8e8e8, 1.));
        }
    }
    frame
}

fn clear() -> Material {
    Material {
        dispersion: 1.,
        specular: 0.,
        shadow: Shadow {
            offset_y: 0.,
            blur: 0.,
            opacity: 0.,
        },
        ..Material::clear()
    }
}

fn stack(frame: &mut Drawing, material: Material) {
    frame
        .accents
        .add(Glass::new(Rect::new(16., 24., 116., 72.)).material(material));
    frame
        .push_layer()
        .scene
        .add(Glass::new(Rect::new(72., 36., 104., 64.)).material(material));
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn clear_switch_edges_at_multiple_scales() -> io::Result<()> {
    for model in [OpticalModel::Enhanced, OpticalModel::Projected] {
        check_scales(model)?;
    }
    Ok(())
}
fn check_scales(model: OpticalModel) -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, view::RGBA);
    studio.set_optical_model(model);
    for scale in [1., 1.25, 2.] {
        let mut flat = artwork(scale, false);
        let capture = Capture::new(&gpu, flat.size);
        let mut render = |frame: &Drawing| {
            studio.draw(&gpu, capture.target(), frame);
            capture.read(&gpu)
        };
        let switch = |dx: f32| Glass::new(Rect::new(32. + dx, 32., 128., 56.)).material(clear());
        flat.accents.add(switch(0.));
        for (x, y, p) in render(&flat)?.enumerate_pixels() {
            let [r, g, b, _] = p.0;
            assert!(
                r.max(g).max(b) - r.min(g).min(b) <= 2,
                "false color at {x},{y}, scale {scale}: {p:?}"
            );
        }

        // Even with depth and full dispersion, zero refraction must leave
        // the stripe edges in place through both overlapping surfaces.
        let mut stripes = artwork(scale, true);
        let original = render(&stripes)?;
        stack(
            &mut stripes,
            Material {
                refraction: 0.,
                ..clear()
            },
        );
        for (x, y, p) in render(&stripes)?.enumerate_pixels() {
            let source = original[(x, y)];
            assert!(
                (0..3).all(|c| p[c].abs_diff(source[c]) <= 3),
                "zero refraction at {x},{y}, scale {scale}: {source:?} -> {p:?}"
            );
        }

        // Cross a pixel center by 1/8 physical pixel. Average over just the
        // curved ends so the stationary straight sides cannot dilute flicker.
        let mut moved = |dx: f32| {
            let mut frame = artwork(scale, true);
            frame.accents.add(switch(dx / scale));
            render(&frame)
        };
        let a = moved(0.4375)?;
        let b = moved(0.5625)?;
        let mut total = 0u32;
        let mut samples = 0u32;
        for (x, y, p) in a.enumerate_pixels() {
            // The midpoint of the two offsets cancels the texel's +0.5.
            let dx = (x as f32 / scale - 96.).abs() - 36.;
            let dy = (y as f32 + 0.5) / scale - 60.;
            let distance = dx.hypot(dy) - 28.;
            if dx > 0. && (-5.0..1.0).contains(&distance) {
                total += u32::from(p[1].abs_diff(b[(x, y)][1]));
                samples += 1;
            } else if dx > 0. && distance > 1. {
                assert_eq!(*p, original[(x, y)], "spill at {x},{y}, scale {scale}");
            }
        }
        let mean = total as f32 / samples as f32;
        assert!(
            mean > 0.05 && mean < 18.,
            "scale {scale}, mean change {mean}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn grazing_angle_reflects_the_outside_color_without_a_white_outline() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, view::RGBA);
    assert_eq!(studio.optical_model(), OpticalModel::Projected);
    let mut frame = artwork(1., false);
    // Nothing red underneath the lens. With no dispersion or specular
    // light, only the exterior reflection can supply the red component.
    frame
        .underlay
        .fill(Rect::new(0., 0., 38., 120.), 0., Ink(0xff1818, 1.));
    frame.accents.add(
        Glass::new(Rect::new(48., 12., 96., 96.)).material(Material {
            dispersion: 0.,
            ..clear()
        }),
    );
    let capture = Capture::new(&gpu, frame.size);
    studio.draw(&gpu, capture.target(), &frame);
    let pixels = capture.read(&gpu)?;
    let rim = pixels[(48, 60)];
    let shoulder = pixels[(51, 60)];
    let center = pixels[(96, 60)];
    assert!(
        rim[0] > shoulder[0].saturating_add(12),
        "{rim:?} {shoulder:?}"
    );
    assert!(rim[0] > rim[1].saturating_add(24), "{rim:?}");
    for channel in 1..=2 {
        assert!(
            rim[channel].abs_diff(center[channel]) <= 2,
            "{rim:?} {center:?}"
        );
    }
    assert!(center[0].abs_diff(center[1]) <= 2, "{center:?}");
    Ok(())
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn projected_side_reflex_and_specular_occlusion() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, view::RGBA);
    studio.set_optical_model(OpticalModel::Projected);
    let size = (192, 160);
    let capture = Capture::new(&gpu, size);
    let mut render = |outside, inside, dispersion| {
        let mut frame = Drawing::new(size, 1., 0);
        let rect = Rect::new(16., 16., 160., 128.);
        frame
            .underlay
            .fill(Rect::new(0., 0., 192., 160.), 0., Ink(outside, 1.));
        frame.underlay.fill(rect, 64., Ink(inside, 1.));
        let mut m = clear().refractions(Refraction::default(), Refraction::new(9., 5.));
        m.specular = 1.;
        m.dispersion = dispersion;
        m.finish.key = 1.85;
        frame.accents.set_light_angle(-90.);
        frame.accents.add(Glass::new(rect).material(m));
        studio.draw(&gpu, capture.target(), &frame);
        capture.read(&gpu)
    };

    // On a neutral substrate the dark silhouette should turn into a soft
    // return of light before settling back to the unlit interior.
    let neutral = render(0x808080, 0x808080, 0.)?;
    let base = neutral[(96, 80)][1];
    for edge in [16u32, 175] {
        let side = |d: u32| neutral[(if edge == 16 { edge + d } else { edge - d }, 80)][1];
        let raised = (2..7).filter(|&d| side(d) > base + 2).count();
        assert!(side(0) < base, "missing dark silhouette at x={edge}");
        assert!(raised >= 2, "missing soft return at x={edge}: {raised}");
        assert!(side(16).abs_diff(base) <= 2, "return too wide at x={edge}");
    }

    // Blue exists only outside the capsule. Its reflection stays saturated
    // at 45 degrees, but the key light washes it out at normal incidence.
    let blue = render(0x008aff, 0x808080, 0.)?;
    let corner = blue[(35, 35)];
    let top = (16..19).map(|y| blue[(96, y)][0]).max().unwrap();
    assert!(corner[2] > corner[0].saturating_add(100), "{corner:?}");
    assert!(top > 155, "key light too weak over blue: red={top}");

    // Equal red and blue in the substrate isolate the colour split
    // from changes in the intensity of the two lamps.
    for dispersion in [0., 0.1] {
        let green = render(0x40b040, 0x40b040, dispersion)?;
        let warm = green[(21, 58)];
        let cool = green[(21, 101)];
        if dispersion == 0. {
            assert_eq!(warm[0], warm[2]);
            assert_eq!(cool[0], cool[2]);
        } else {
            assert!(warm[0] > warm[2] + 8, "{warm:?}");
            assert!(cool[2] > cool[0] + 8, "{cool:?}");
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn capsule_tapers_a_rail_but_preserves_a_concentric_cap() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, view::RGBA);
    let size = (368, 368);
    let capture = Capture::new(&gpu, size);
    for vertical in [false, true] {
        let mut frame = Drawing::new(size, 1., 0);
        let rect = |x, y, w, h| {
            if vertical {
                Rect::new(y, x, h, w)
            } else {
                Rect::new(x, y, w, h)
            }
        };
        let mut m = clear().refractions(Refraction::new(69., 8.5), Refraction::new(5.5, 72.));
        m.refraction = 0.92;
        m.dispersion = 0.;
        let glass = Glass::new(rect(50., 97., 268., 174.)).material(m);
        frame.accents.add(glass);
        // The circular rail end and the right cap have the same centre.
        frame
            .underlay
            .fill(rect(0., 0., 368., 368.), 0., Ink(0, 1.));
        frame
            .underlay
            .fill(rect(8., 122., 285., 124.), 62., Ink(0xffffff, 1.));
        studio.draw(&gpu, capture.target(), &frame);
        let image = capture.read(&gpu)?;
        let sample = |x, y| image[if vertical { (y, x) } else { (x, y) }][0];
        for side in [0, 1] {
            let y = |offset: u32| {
                if side == 0 {
                    184 - offset
                } else {
                    183 + offset
                }
            };
            // The same scan line lies outside the tapered end but inside
            // the flat rail. Both halves must narrow by the same amount.
            assert!(sample(87, y(58)) < 50);
            assert!(sample(87, y(46)) > 200);
            assert!(sample(184, y(58)) > 200);
            assert!(sample(184, y(66)) < 50);
            assert!(sample(270, y(41)) > 200);
            assert!(sample(270, y(51)) < 50);
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn opposite_rims_shift_in_opposite_directions_on_a_retained_surface() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, view::RGBA);
    let mut frame = Drawing::new((256, 200), 1., 0);
    let target = Capture::new(&gpu, frame.size);
    frame
        .underlay
        .fill(Rect::new(0., 0., 128., 200.), 0., Ink(0xff0000, 1.));
    frame
        .underlay
        .fill(Rect::new(128., 0., 128., 200.), 0., Ink(0x0000ff, 1.));
    let m = clear().refractions(Refraction::default(), Refraction::new(32., 12.));
    frame
        .accents
        .add(Glass::new(Rect::new(20., 56., 216., 88.)).material(m));
    let mut draw = |shift| {
        frame.accents.set_reflection_shift(Vec2::new(shift, 0.));
        studio.draw(&gpu, target.target(), &frame);
        target.read(&gpu)
    };
    let original = draw(0.)?;
    for (shift, top, bottom) in [(0.8, 2, 0), (-0.8, 0, 2)] {
        let moved = draw(shift)?;
        assert!(moved[(128, 58)][top] > 245);
        assert!(moved[(128, 141)][bottom] > 245);
        assert_eq!(original[(128, 100)], moved[(128, 100)]);
    }
    assert!(draw(0.)? == original, "retained image did not reset");
    Ok(())
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn projected_shadow_stays_continuous_at_the_saddle_of_a_union() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, view::RGBA);
    let mut frame = Drawing::new((401, 300), 1., 0);
    let target = Capture::new(&gpu, frame.size);
    frame
        .underlay
        .fill(Rect::new(0., 0., 401., 300.), 0., Ink(0xffffff, 1.));
    let mut mat = clear();
    mat.shadow = Shadow {
        offset_y: 64.,
        blur: 28.,
        opacity: 0.36,
    };
    let group = frame.accents.add_container(72., 0);
    // Both normals cancel at x=200.5. The projected saddle lies below
    // the actual neck, so every pixel here sees only the soft shadow.
    for x in [20.5, 212.5] {
        frame.accents.add(
            Glass::new(Rect::new(x, 26.5, 168., 168.))
                .material(mat)
                .container(group),
        );
    }
    studio.draw(&gpu, target.target(), &frame);
    let image = target.read(&gpu)?;
    let centre = image[(200, 174)][1];
    assert!(centre < 220, "missing shadow at the saddle: {centre}");
    for x in 195..=205 {
        assert!(image[(x, 174)][1].abs_diff(centre) < 6);
    }
    Ok(())
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn projection_moves_beneath_the_clear_interior() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, view::RGBA);
    let capture = Capture::new(&gpu, (192, 120));
    let mut sample = |model, offset_y| {
        let mut frame = artwork(1., false);
        frame
            .underlay
            .fill(Rect::new(0., 0., 192., 120.), 0., Ink(0xdfdfdf, 1.));
        let mut m = clear();
        m.refraction = 0.;
        m.shadow = Shadow {
            offset_y,
            blur: 6.,
            opacity: 0.36,
        };
        frame
            .accents
            .add(Glass::new(Rect::new(26., 20., 140., 80.)).material(m));
        studio.set_optical_model(model);
        studio.draw(&gpu, capture.target(), &frame);
        capture.read(&gpu)
    };
    let down = sample(OpticalModel::Projected, 18.)?;
    let up = sample(OpticalModel::Projected, -18.)?;
    let previous = sample(OpticalModel::Enhanced, 18.)?;
    assert!(down[(96, 40)][0] + 30 < up[(96, 40)][0]);
    assert!(up[(96, 79)][0] + 30 < down[(96, 79)][0]);
    assert_eq!(previous[(96, 40)][0], 223);
    assert_eq!(down[(96, 60)], previous[(96, 60)]);
    Ok(())
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn switching_models_refreshes_each_retained_layer() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, view::RGBA);
    let mut frame = artwork(1., true);
    stack(
        &mut frame,
        Material {
            specular: 0.65,
            ..clear()
        },
    );
    let capture = Capture::new(&gpu, frame.size);
    let render = |studio: &mut Studio, model| {
        studio.set_optical_model(model);
        studio.draw(&gpu, capture.target(), &frame);
        capture.read(&gpu)
    };
    let projected = render(&mut studio, OpticalModel::Projected)?;
    let enhanced = render(&mut studio, OpticalModel::Enhanced)?;
    assert!(projected != enhanced);
    let classic = render(&mut studio, OpticalModel::Classic)?;
    // Each exposed tip belongs to only one optical pass. Redrawing just
    // the final pass would leave the left tip in the previous model.
    for xs in [16..52, 144..176] {
        let changed = classic
            .enumerate_pixels()
            .filter(|&(x, y, p)| xs.contains(&x) && p[1].abs_diff(enhanced[(x, y)][1]) > 2)
            .count();
        assert!(changed > 20, "only {changed} changed pixels in {xs:?}");
    }
    studio.release_targets();
    assert!(
        classic == render(&mut studio, OpticalModel::Classic)?,
        "stale classic layer"
    );
    assert!(
        enhanced == render(&mut studio, OpticalModel::Enhanced)?,
        "enhanced image not restored"
    );
    assert!(
        projected == render(&mut studio, OpticalModel::Projected)?,
        "stale projected layer"
    );
    Ok(())
}

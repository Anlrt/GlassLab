#![cfg(feature = "drawing")]

use glass_lab::{
    optics::{Appearance, Glass, GlassRole, Material, Rect, Shape},
    view::{self, Capture, Composition, Drawing, Gpu, Ink, OpticalModel, Studio},
};
use std::io;

const SIZE: (u32, u32) = (320, 112);
const BOTH: Appearance = Appearance {
    reduce_transparency: true,
    increase_contrast: true,
};

#[test]
fn planes_inherit_preferences_without_rebuilding_the_composition() {
    let mut scene = Composition::new(SIZE, 1.);
    scene.set_appearance(BOTH);
    for _ in 0..2 {
        let mut group = scene.root();
        for _ in 0..4 {
            group.glass(Glass::new(Rect::new(0., 0., 64., 32.)));
            group.content(|ink| {
                assert_eq!(ink.appearance(), BOTH);
                ink.clipped(Rect::new(0., 0., 0., 0.), |c| {
                    assert_eq!(c.appearance(), BOTH)
                });
                ink.dot(20., 15., 9., Ink(0, 1.));
            });
        }
        let frame = scene.drawing();
        assert_eq!(frame.layers.len(), 2);
        assert_eq!(frame.accents.appearance(), BOTH);
        assert!(
            frame
                .layers
                .iter()
                .all(|l| l.scene.appearance() == BOTH && l.ink.appearance() == BOTH)
        );
        scene.reset(SIZE, 1.);
        assert_eq!(scene.appearance(), BOTH);
    }
    scene.set_appearance(Appearance::default());
    assert_eq!(scene.drawing().underlay.appearance(), Appearance::default());
}

fn luminance(rgb: image::Rgba<u8>) -> f32 {
    let linear = |channel: u8| {
        let v = f32::from(channel) / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2])
}

fn sample(appearance: Appearance, background: u32) -> Drawing {
    let mut frame = Drawing::new(SIZE, 1., 0);
    frame.set_appearance(appearance);
    let base = &mut frame.underlay;
    base.fill(Rect::new(0., 0., 320., 112.), 0., Ink(background, 1.));
    if background == 0x808080 {
        for x in (0..320).step_by(8) {
            for y in (0..112).step_by(8) {
                let colour = if (x + y) % 16 == 0 { 0 } else { 0xffffff };
                base.fill(Rect::new(x as f32, y as f32, 8., 8.), 0., Ink(colour, 1.));
            }
        }
    }
    for (x, dark_ink) in [(12., false), (172., true)] {
        let mut m = Material::panel();
        // Exercise both polarity choices, including the Classic model.
        if dark_ink {
            m.finish.adaptation = -1.;
        }
        let panel = Glass::new(Rect::new(x, 12., 136., 88.))
            .material(m)
            .shape(Shape::Continuous(24.));
        frame.accents.add(panel);
        frame.ink.text(
            "Aa",
            [x + 68., 55.],
            25.,
            Ink(if dark_ink { 0 } else { 0xffffff }, 1.),
            true,
            0.5,
        );
    }
    // A held marker straddles text that was painted before this pass.
    let top = frame.push_layer();
    top.scene
        .add(Glass::new(Rect::new(34., 34., 92., 44.)).role(GlassRole::Overlay));
    top.scene
        .add(Glass::new(Rect::new(115., 45., 20., 20.)).role(GlassRole::Handle));
    frame
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn readable_surfaces_preserve_underlying_ink_and_recover_after_toggling() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, view::RGBA);
    let capture = Capture::new(&gpu, SIZE);
    for model in [
        OpticalModel::Projected,
        OpticalModel::Enhanced,
        OpticalModel::Classic,
    ] {
        studio.set_optical_model(model);
        let mut render = |a, colour| {
            studio.draw(&gpu, capture.target(), &sample(a, colour));
            capture.read(&gpu)
        };
        let original = render(Appearance::default(), 0x808080)?;
        for mode in [
            Appearance {
                reduce_transparency: false,
                ..BOTH
            },
            Appearance {
                increase_contrast: false,
                ..BOTH
            },
            BOTH,
        ] {
            let mut opaque_pixel = None;
            let mut worst = f32::INFINITY;
            for backdrop in [0, 0xffffff, 0x808080] {
                let img = render(mode, backdrop)?;
                for x in 40..120 {
                    // Sample the material away from edges and glyph outlines.
                    let light_text = 1.05 / (luminance(img[(x, 25)]) + 0.05);
                    let dark_text = (luminance(img[(x + 160, 25)]) + 0.05) / 0.05;
                    worst = worst.min(light_text).min(dark_text);
                }
                assert!(worst >= 7., "{model:?} {mode:?} worst contrast {worst}");
                if mode.reduce_transparency {
                    let pixels = [img[(77, 25)], img[(237, 25)], img[(125, 55)]];
                    assert_eq!(*opaque_pixel.get_or_insert(pixels), pixels);
                    assert!(luminance(pixels[2]) > 0.7);
                    // Both real glyphs survive. The bright one is under the overlay.
                    let mut bright = 0;
                    let mut dark = 0;
                    for x in 60..100 {
                        for y in 40..70 {
                            bright += usize::from(luminance(img[(x, y)]) > 0.9);
                            dark += usize::from(luminance(img[(x + 160, y)]) < 0.02);
                        }
                    }
                    assert!(
                        bright > 20 && dark > 20,
                        "missing foreground {bright}/{dark}"
                    );
                }
            }
            eprintln!("{model:?} {mode:?} minimum interior contrast {worst:.2}");
        }
        assert!(
            original == render(Appearance::default(), 0x808080)?,
            "stale retained {model:?} frame"
        );
    }
    Ok(())
}

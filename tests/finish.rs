use glass_lab::optics::{Color, Material, Refraction};

#[test]
fn material_interpolation_keeps_the_hue_and_both_band_endpoints() {
    let a = Material::panel().tinted(Color::hex(0x224466).with_alpha(0.6));
    let b = Material::lens().refractions(Refraction::new(12., 3.), Refraction::new(2., 1.));
    let half = a.mix(b, 0.5);
    assert_eq!(a.mix(b, -1.).finish, a.finish);
    assert_eq!(a.mix(b, 2.).finish, b.finish);
    assert_eq!(half.tint.unwrap().rgb, 0x224466);
    assert_eq!(half.tint.unwrap().alpha, 0.3);
    assert_eq!(half.finish.outer, Refraction::new(5.5, 3.));
    assert_eq!(half.depth, 23.5);
    assert_eq!(half.finish.width_weight, 0.5);
    assert_eq!(half.finish.inner_width, 3.);
    assert_eq!(half.mix(a, 0.5).finish.width_weight, 0.25);
    assert!(a.mix(b, 1.).tint.is_none());
}

#[cfg(feature = "drawing")]
mod gpu {
    use super::*;
    use glass_lab::{
        optics::{Glass, Rect, Shape},
        view::{self, Capture, Drawing, Gpu, Ink, Studio},
        wgpu::Features,
    };
    use std::io;

    const SIZE: (u32, u32) = (192, 112);
    fn scene(mat: Material, base: u32) -> Drawing {
        let mut frame = Drawing::new(SIZE, 1., 0);
        frame
            .underlay
            .fill(Rect::new(0., 0., 192., 112.), 0., Ink(base, 1.));
        frame.accents.set_light_angle(-90.);
        frame.accents.add(
            Glass::new(Rect::new(16., 16., 160., 80.))
                .shape(Shape::Continuous(34.))
                .material(mat),
        );
        frame
    }

    #[test]
    #[ignore = "requires a graphics adapter and Windows fonts"]
    fn material_functions_are_independent() -> io::Result<()> {
        let gpu = Gpu::new(&view::instance(), None)?;
        let mut studio = Studio::new(&gpu.device, view::RGBA);
        let capture = Capture::new(&gpu, SIZE);
        let mut render = |frame: &Drawing| {
            studio.draw(&gpu, capture.target(), frame);
            capture.read(&gpu)
        };
        let mut plain = Material::clear();
        plain.specular = 0.;
        plain.refraction = 0.;
        plain.shadow.opacity = 0.;
        let mut mat = plain;
        mat.finish.adaptation = 1.;
        let bright = render(&scene(mat, 0xffffff))?;
        let dark = render(&scene(mat, 0x141414))?;
        assert!(bright[(96, 56)][0] < 125);
        assert!(dark[(96, 56)][0].abs_diff(20) <= 2);
        mat.finish.adaptation = -1.;
        assert!(render(&scene(mat, 0))?[(96, 56)][0] > 160);

        // Only the outside of the pane is coloured.
        let edge = |m| {
            let mut s = scene(m, 0x101010);
            s.underlay
                .fill(Rect::new(0., 0., 192., 16.), 0., Ink(0xff0000, 1.));
            s
        };
        mat = plain;
        mat.finish.transition = 18.;
        mat.finish.bleed = 0.45;
        let spill = render(&edge(mat))?;
        assert!(spill[(96, 20)][0] > 110 && spill[(96, 20)][1] < 22);
        assert!(spill[(96, 56)][0].abs_diff(16) <= 1);
        mat = plain.refractions(Refraction::default(), Refraction::new(9., 6.));
        let outside = render(&edge(mat))?;
        assert!(outside[(96, 17)][0] > 210 && outside[(96, 25)][0] < 22);

        // The filter must preserve more texture near the edge than at depth.
        mat = plain;
        mat.frost = 12.;
        mat.finish.transition = 20.;
        mat.finish.edge_frost = 0.;
        let mut bars = scene(mat, 0);
        for x in (0..192).step_by(4) {
            bars.underlay
                .fill(Rect::new(x as f32, 0., 2., 112.), 0., Ink(0xffffff, 1.));
        }
        let striped = render(&bars)?;
        let contrast = |y: u32| striped[(96, y)][1].abs_diff(striped[(98, y)][1]);
        assert!(contrast(17) > 140 && contrast(56) < 12);
        // Keep only one light at a time on the same pair of horizontal edges.
        mat = Material::clear();
        mat.finish.fill = 0.;
        let key = render(&scene(mat, 0))?;
        mat.finish.key = 0.;
        mat.finish.fill = 1.;
        let fill = render(&scene(mat, 0))?;
        assert!(key[(96, 17)][0] > fill[(96, 17)][0] + 10);
        assert!(fill[(96, 94)][0] > key[(96, 94)][0] + 10);
        Ok(())
    }

    #[test]
    #[ignore = "requires a graphics adapter and Windows fonts"]
    fn optional_half_colour_matches_full_precision() -> io::Result<()> {
        let instance = view::instance();
        let render = |gpu: Gpu| {
            let mut studio = Studio::new(&gpu.device, view::RGBA);
            let capture = Capture::new(&gpu, SIZE);
            let mut s = scene(
                Material::regular().tinted(Color::hex(0x1055b0).with_alpha(0.13)),
                0x071325,
            );
            s.underlay.dot(80., 38., 44., Ink(0xffbe80, 1.));
            studio.draw(&gpu, capture.target(), &s);
            capture.read(&gpu)
        };
        let full = render(Gpu::new(&instance, None)?)?;
        let gpu = Gpu::with_half_color(&instance, None)?;
        let half = gpu.device.features().contains(Features::SHADER_F16);
        let backend = gpu.name.clone();
        let candidate = render(gpu)?;
        let max = full
            .as_raw()
            .iter()
            .zip(candidate.as_raw())
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        eprintln!("{backend}: half colour active = {half}, maximum channel difference = {max}");
        assert!(max <= if half { 2 } else { 0 });
        Ok(())
    }
}

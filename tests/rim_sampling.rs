//! A compressed reflection must cover a pixel continuously as the glass moves.
#![cfg(feature = "drawing")]

use glass_lab::optics::{Glass, Material, Rect, Refraction};
use glass_lab::view::{self, Capture, Drawing, Gpu, Ink, OpticalModel, Studio};
use std::io;

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn projected_return_filters_steep_edges_without_softening_shallow_ones() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, view::RGBA);
    studio.set_optical_model(OpticalModel::Projected);
    let size = (256, 320);
    let capture = Capture::new(&gpu, size);
    let mut render = |depth, boundary, top| {
        let mut frame = Drawing::new(size, 1., 0);
        frame
            .underlay
            .fill(Rect::new(0., 0., 256., 320.), 0., Ink(0, 1.));
        frame
            .underlay
            .fill(Rect::new(0., 0., 256., boundary), 0., Ink(0xffffff, 1.));
        let mut m =
            Material::clear().refractions(Refraction::default(), Refraction::new(depth, 6.));
        m.specular = 0.;
        m.dispersion = 0.;
        m.shadow.opacity = 0.;
        frame
            .accents
            .add(Glass::new(Rect::new(16., top, 224., 112.)).material(m));
        studio.draw(&gpu, capture.target(), &frame);
        capture.read(&gpu)
    };

    // At depth 172 the cubic return maps y=194.5 to y=104 when the
    // distance inside the glass is 2.895306 px. Each 1/8 px of motion
    // sweeps more than five source texels past the same output pixel.
    let mut ramp = [0u8; 5];
    for (sample, dy) in ramp.iter_mut().zip([-0.375, -0.125, 0., 0.125, 0.375]) {
        *sample = render(172., 104., 191.604_69 + dy)?[(128, 194)][1];
    }
    eprintln!("Projected return at subpixel offsets: {ramp:?}");
    // Capture encodes sRGB. Half coverage in linear light is ~188.
    let light = ramp.map(|v| ((v as f32 / 255. + 0.055) / 1.055).powf(2.4));
    for (measured, expected) in light.into_iter().zip([0.125, 0.375, 0.5, 0.625, 0.875]) {
        assert!(
            (measured - expected).abs() < 0.10,
            "aliased or blurred return: {ramp:?}"
        );
    }
    assert!(
        ramp.windows(2).all(|p| p[0] < p[1]),
        "non-monotone return: {ramp:?}"
    );

    // A much shallower profile traverses only three source texels per
    // output pixel. Two neighbouring samples must still resolve the edge.
    let shallow = render(8., 188., 192.)?;
    let pair = [shallow[(128, 193)][1], shallow[(128, 194)][1]];
    assert!(pair[0] > 220 && pair[1] < 35, "shallow return: {pair:?}");
    Ok(())
}

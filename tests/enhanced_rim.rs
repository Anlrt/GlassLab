//! Spectral filtering of thin artwork beneath a clear, small control.
#![cfg(feature = "drawing")]

use glass_lab::optics::{Glass, Material, Rect};
use glass_lab::view::{self, Capture, Drawing, Gpu, Ink, OpticalModel, Studio};
use std::io;

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn dispersed_rays_filter_their_own_source_width() -> io::Result<()> {
    for model in [OpticalModel::Enhanced, OpticalModel::Projected] {
        spectral_footprint(model)?;
    }
    Ok(())
}

fn spectral_footprint(model: OpticalModel) -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, view::RGBA);
    studio.set_optical_model(model);
    let mut frame = Drawing::new((96, 64), 1., 0);
    frame
        .underlay
        .fill(Rect::new(0., 0., 96., 64.), 0., Ink(0, 1.));

    // At 1.5 px inside this 16 px radius the three rays land within 0.07 px
    // of texels 6, 8 and 10. Place a one-texel line on each ray. Reflection
    // sees only black. With a shared green footprint the result is grey.
    for (offset, color) in [(6., 0xff0000), (8., 0x00ff00), (10., 0x0000ff)] {
        for y in [16. + offset, 47. - offset] {
            frame
                .underlay
                .fill(Rect::new(0., y, 96., 1.), 0., Ink(color, 1.));
        }
    }
    frame
        .accents
        .add(Glass::new(Rect::new(8., 16., 80., 32.)).material(Material {
            refraction: 0.8,
            dispersion: 1.,
            specular: 0.,
            ..Material::clear()
        }));
    let capture = Capture::new(&gpu, frame.size);
    studio.draw(&gpu, capture.target(), &frame);
    let image = capture.read(&gpu)?;
    for y in [17, 46] {
        let [r, g, b, _] = image[(48, y)].0;
        eprintln!("Spectral footprint at row {y}: {r}, {g}, {b}");
        // The blue ray sweeps a wider interval than green, red the narrowest.
        // Leave headroom for differences in sampler precision and rounding.
        assert!(
            b > 60 && g > b.saturating_add(12) && r > g.saturating_add(5),
            "unexpected spectral footprint at row {y}: {r}, {g}, {b}"
        );
    }
    Ok(())
}

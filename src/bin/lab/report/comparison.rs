//! Capture the exact same drawing with both optical responses. Stitch only
//! after GPU readback so the two sides have identical wallpaper coordinates.
use glass_lab::{
    Profile,
    optics::{Glass, Rect},
    view::{Capture, Drawing, Gpu, Ink, OpticalModel, Studio},
};
use std::{io, path::Path};

const WIDTH: u32 = 704;
const HEIGHT: u32 = 820;
const WHITE: Ink = Ink(0xf4f8ff, 1.);
const DARK: Ink = Ink(0x0b1325, 1.);

fn target() -> Drawing {
    let mut frame = Drawing::new((WIDTH, HEIGHT), 1., 0);
    let c = &mut frame.underlay;
    let width = WIDTH as f32;
    c.fill(
        Rect::new(0., 0., width, HEIGHT as f32),
        0.,
        Ink(0x091126, 0.42),
    );
    // Both high-contrast lines and the lower contrast weave cross the rim.
    for i in 0..15 {
        let x = 16. + i as f32 * 48.;
        c.line([x, 96.], [x, 546.], 1., Ink(0xbcdaff, 0.21));
    }
    for i in 0..9 {
        let y = 124. + i as f32 * 48.;
        c.line([0., y], [width, y], 1., Ink(0xbcdaff, 0.21));
    }
    for (y, thickness) in [(380., 10.), (407., 2.), (421., 2.)] {
        c.line([-5., y], [width + 5., y - 184.], thickness, WHITE);
    }
    let m = Profile::default().material();
    frame
        .accents
        .add(Glass::new(Rect::new(168., 134., 368., 368.)).material(m));
    c.fill(Rect::new(0., 546., width, 274.), 0., Ink(0xe8ecf3, 1.));
    c.fill(Rect::new(133., 611., 438., 148.), 74., Ink(0x26be60, 1.));
    c.line([206., 666.], [206., 704.], 7., WHITE);
    frame
        .accents
        .add(Glass::new(Rect::new(346., 588., 226., 194.)).material(m));
    frame
}

pub(super) fn render(gpu: &Gpu, studio: &mut Studio, path: &Path) -> io::Result<()> {
    let original = studio.optical_model();
    let mut drawing = target();
    let image = Capture::new(gpu, drawing.size);
    let mut sheet = image::RgbaImage::new(3 * WIDTH, HEIGHT);
    for (column, model, name, version, color) in [
        (
            0,
            OpticalModel::Classic,
            "Классическая оптика",
            "0.3.0",
            Ink(0xbebaff, 1.),
        ),
        (
            1,
            OpticalModel::Enhanced,
            "Улучшенная оптика",
            "0.6.3",
            Ink(0x95ffe9, 1.),
        ),
        (
            2,
            OpticalModel::Projected,
            "Проекция",
            "0.6.5",
            Ink(0xffcc88, 1.),
        ),
    ] {
        drawing.ink = Default::default();
        let c = &mut drawing.ink;
        c.fill(Rect::new(0., 0., WIDTH as f32, 96.), 0., DARK);
        c.text(name, [36., 46.], 27., WHITE, true, 0.);
        c.fill(Rect::new(572., 28., 96., 40.), 20., Ink(color.0, 0.10));
        c.text(version, [620., 47.], 20., color, true, 0.5);
        if column > 0 {
            c.line([0., 0.], [0., HEIGHT as f32], 2., Ink(0x9ec3e5, 0.35));
        }
        studio.set_optical_model(model);
        studio.draw(gpu, image.target(), &drawing);
        image::imageops::replace(&mut sheet, &image.read(gpu)?, column * i64::from(WIDTH), 0);
    }
    studio.set_optical_model(original);
    sheet
        .save_with_format(path, image::ImageFormat::Png)
        .map_err(io::Error::other)
}

//! Deterministic UI samples without the cost of exporting a full sequence.
//! Keep the historical --preview format independent of this diagnostic.
use super::{Capture, Gpu, Hit, Lab, Studio, Vec2};
use glass_lab::{
    optics::{Glass, Rect},
    view::{Composition, Ink},
};
use image::{RgbaImage, imageops};
use std::{
    fs::File,
    hint::black_box,
    io::{self, Write},
    path::Path,
    time::Instant,
};

fn advance(lab: &mut Lab, ticks: usize) {
    for _ in 0..ticks {
        lab.update(1. / 120.);
    }
}

// Preserve source pixels. The sheets use fixed-size slots, so a change in
// placement or scale remains visible instead of being normalized away.
fn crop(source: &RgbaImage, center: Vec2, width: u32, height: u32) -> RgbaImage {
    let x = (center.x.round() as u32)
        .saturating_sub(width / 2)
        .min(source.width() - width);
    let y = (center.y.round() as u32)
        .saturating_sub(height / 2)
        .min(source.height() - height);
    imageops::crop_imm(source, x, y, width, height).to_image()
}
fn save(image: &RgbaImage, path: &Path) -> io::Result<()> {
    image
        .save_with_format(path, image::ImageFormat::Png)
        .map_err(io::Error::other)
}

pub(super) fn run(gpu: &Gpu, stage: &mut Studio, out: &Path) -> io::Result<()> {
    mixer(gpu, stage, out)?;
    menu(gpu, stage, out)?;
    fusion(gpu, stage, out)
}

fn mixer(gpu: &Gpu, stage: &mut Studio, out: &Path) -> io::Result<()> {
    let mut measurements = File::create(out.join("layout.csv"))?;
    writeln!(
        measurements,
        "width,height,scale,open,changing,iterations,ns_per_update_and_bounds,requests"
    )?;
    for (index, size) in [(936, 810), (1920, 860), (1500, 1075)]
        .into_iter()
        .enumerate()
    {
        let mut lab = Lab::new(size);
        lab.optical_model = stage.optical_model();
        lab.activate(Hit::Tab(4));
        let capture = Capture::new(gpu, size);
        let scale = lab.layout.scale;
        let w = (704. * scale).ceil() as u32;
        let h = (628. * scale).ceil() as u32;
        let mut sheet = RgbaImage::new(2 * w, h);
        let center = Vec2::new(lab.layout.center.x, lab.layout.h * 0.5) * scale;
        for open in [false, true] {
            if open {
                lab.activate(Hit::Mixer);
            }
            advance(&mut lab, 180);
            stage.draw(gpu, capture.target(), &lab.draw(&gpu.name));
            let panel = crop(&capture.read(gpu)?, center, w, h);
            imageops::replace(&mut sheet, &panel, i64::from(w) * i64::from(open), 0);
            for changing in [false, true] {
                let mut probe = Lab::new(size);
                probe.activate(Hit::Tab(4));
                if open {
                    probe.activate(Hit::Mixer);
                }
                advance(&mut probe, 180);
                let mut requests = 0;
                let start = Instant::now();
                const N: usize = 512;
                for i in 0..N {
                    let quick = black_box(&mut probe.quick);
                    if changing {
                        quick.adjust(1, if i % 2 == 0 { 0.25 } else { 0.75 });
                    }
                    requests += usize::from(quick.advance(1. / 120., false));
                    for row in 0..if open { 5 } else { 2 } {
                        black_box(quick.rail(row, probe.layout, false));
                    }
                }
                let ns = start.elapsed().as_nanos() / N as u128;
                writeln!(
                    measurements,
                    "{},{},{scale:.3},{open},{changing},{N},{ns},{requests}",
                    size.0, size.1
                )?;
                if !changing && requests != 0 {
                    return Err(io::Error::other("Settled mixer still requests frames"));
                }
            }
        }
        save(&sheet, &out.join(format!("mixer-{index}.png")))?;
    }
    Ok(())
}

fn menu(gpu: &Gpu, stage: &mut Studio, out: &Path) -> io::Result<()> {
    let size = (1440, 860);
    let mut lab = Lab::new(size);
    lab.optical_model = stage.optical_model();
    lab.activate(Hit::Tab(2));
    lab.activate(Hit::Menu);
    advance(&mut lab, 180);
    let capture = Capture::new(gpu, size);
    let mut sheet = RgbaImage::new(3 * 448, 2 * 404);
    for (i, (toggle, ticks)) in [
        (true, 4),
        (false, 6),
        (true, 5),
        (true, 6),
        (false, 10),
        (false, 120),
    ]
    .into_iter()
    .enumerate()
    {
        if toggle {
            lab.activate(Hit::Menu);
        }
        advance(&mut lab, ticks);
        stage.draw(gpu, capture.target(), &lab.draw(&gpu.name));
        let image = capture.read(gpu)?;
        let tile = crop(&image, lab.layout.center, 448, 404);
        imageops::replace(
            &mut sheet,
            &tile,
            448 * (i % 3) as i64,
            404 * (i / 3) as i64,
        );
    }
    save(&sheet, &out.join("menu-motion.png"))
}

fn fusion(gpu: &Gpu, stage: &mut Studio, out: &Path) -> io::Result<()> {
    let size = (320, 184);
    let capture = Capture::new(gpu, size);
    let mut frame = Composition::new(size, 1.);
    let mut sheet = RgbaImage::new(3 * size.0, 2 * size.1);
    // The same locations on approach and separation should give the same
    // output, even when the previous image had a different topology.
    for (i, gap) in [36., 8., -10., -10., 8., 36.].into_iter().enumerate() {
        frame.reset(size, 1.);
        let mut root = frame.root();
        root.content(|c| {
            for y in [52., 80., 108., 136.] {
                c.line([0., y], [320., y - 28.], 3., Ink(0x99ffed, 1.));
            }
        });
        root.group(Vec2::new(16., 12.), |g| {
            g.group(Vec2::new(144., 80.), |nested| {
                nested.fuse(
                    24.,
                    0,
                    [-1., 1.].map(|sign| {
                        Glass::new(Rect::centered(
                            Vec2::new(sign * (58. + gap * 0.5), 0.),
                            Vec2::splat(116.),
                        ))
                    }),
                );
            });
        });
        stage.draw(gpu, capture.target(), frame.drawing());
        let image = capture.read(gpu)?;
        let x = (i % 3) as u32 * size.0;
        if i >= 3 {
            let previous = imageops::crop_imm(&sheet, 2 * size.0 - x, 0, size.0, size.1);
            if previous.to_image() != image {
                return Err(io::Error::other("Fusion reversal mismatch"));
            }
        }
        imageops::replace(
            &mut sheet,
            &image,
            x.into(),
            (i / 3) as i64 * i64::from(size.1),
        );
    }
    save(&sheet, &out.join("fusion.png"))
}

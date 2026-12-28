//! Custom icon and label with no desktop event loop.
//! cargo run --release --no-default-features --features drawing --example surfaces -- surfaces.png
use glass_lab::{
    controls::{Surface, paint_controls},
    optics::{Color, Material, Rect, Shape},
    view::{self, Capture, Composition, Gpu, Ink, Studio},
};
use std::io;

fn main() -> io::Result<()> {
    let path = std::env::args_os()
        .nth(1)
        .unwrap_or_else(|| "surfaces.png".into());
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, view::RGBA);
    let output = Capture::new(&gpu, (1440, 560));
    let mut frame = Composition::new((1440, 560), 2.);
    let panel = Surface::frosted().shape(Shape::Rounded(38.));
    let pause_button = Surface::clear().circle();
    let track = Surface::new(Material {
        tint: Some(Color::hex(0x56eec6).with_alpha(0.13)),
        ..Material::clear()
    })
    .shape(Shape::Rounded(22.));
    let stop = Surface::flat();

    panel.compose(
        &mut frame.root(),
        Rect::new(54., 48., 612., 184.),
        |ui, _| {
            let light = Ink(0xf6fbff, 1.);
            let mint = Ink(0x99ffed, 1.);
            ui.content(|c| c.text("Playback", [32., 42.], 25., light, true, 0.));
            let pause = pause_button.content(|c, r| {
                let at = r.center();
                for offset in [-5., 5.] {
                    c.line(
                        [at.x + offset, at.y - 9.],
                        [at.x + offset, at.y + 9.],
                        5.,
                        light,
                    );
                }
            });
            let progress = track.layers(
                |c, r| c.fill(Rect::new(r.x, r.y + 40., r.width * 0.62, 6.), 3., mint),
                |c, r| {
                    c.text(
                        "01:24   /   02:15",
                        [r.center().x, r.y + 22.],
                        16.,
                        light,
                        true,
                        0.5,
                    )
                },
            );
            let action = stop.content(|c, r| {
                c.fill(r, r.height / 2., mint);
                c.fill(
                    Rect::new(r.x + 21., r.center().y - 6., 12., 12.),
                    2.,
                    Ink(0x09213b, 1.),
                );
                c.text(
                    "Stop",
                    [r.x + 42., r.center().y],
                    18.,
                    Ink(0x09213b, 1.),
                    true,
                    0.,
                );
            });
            paint_controls(
                ui,
                &[
                    (&pause, Rect::new(32., 82., 68., 68.)),
                    (&progress, Rect::new(120., 82., 324., 68.)),
                    (&action, Rect::new(464., 90., 116., 52.)),
                ],
            );
        },
    );

    studio.draw(&gpu, output.target(), frame.drawing());
    output.save(&gpu, path)
}

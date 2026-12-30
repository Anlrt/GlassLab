//! Control batching and pixel parity with an explicit, absolute-coordinate frame.
#![cfg(feature = "drawing")]

use glass_lab::{
    controls::{
        GlassButton, GlassPanel, GlassSlider, GlassSwitch, Paint, SegmentedControl, Surface,
        paint_controls,
    },
    optics::{Rect, Vec2},
    view::{self, Capture, Composition, Drawing, Gpu, Ink, OpticalModel, Size, Studio},
};
use std::io;

#[test]
fn hundreds_of_peers_share_the_same_two_optical_passes() {
    let switch = GlassSwitch::new(true);
    let slider = GlassSlider::new(0.5);
    for count in [10, 50, 100, 500] {
        let peers: Vec<(&dyn Paint, Rect)> = (0..count)
            .map(|i| {
                let control: &dyn Paint = if i % 2 == 0 { &switch } else { &slider };
                let x = 20. + (i % 20) as f32 * 128.;
                let y = 20. + (i / 20) as f32 * 64.;
                (control, Rect::new(x, y, 92., 32.))
            })
            .collect();
        let mut frame = Composition::new((2600, 1640), 1.);
        GlassPanel::new().draw(&mut frame.root(), Rect::new(20., 20., 2560., 1600.), |ui| {
            paint_controls(ui, &peers);
        });
        assert_eq!(frame.pass_count(), 2);
        assert_eq!(frame.drawing().accents.layers().len(), count);
    }
}

fn frames(size: Size, scale: f32, changed: bool) -> (Composition, Drawing) {
    let panel = GlassPanel::new();
    let toggle = GlassSwitch::new(changed);
    let slider = GlassSlider::new(if changed { 0.75 } else { 0.25 });
    let mode = SegmentedControl::new(&["Clear", "Frosted"], usize::from(changed));
    let button = GlassButton::new(if changed { "Apply" } else { "Save" });
    let badge = if changed {
        Surface::frosted()
    } else {
        Surface::flat()
    }
    .circle();
    let line = Ink(0x59ddca, 1.);
    let face = Ink(0xffffff, 1.);
    let custom = badge.layers(
        |c, r| c.line([r.x, r.center().y], [r.x + r.width, r.center().y], 4., line),
        |c, r| c.dot(r.center().x, r.center().y, 3., face),
    );
    let rects = [
        Rect::new(40., 37.5, 103.5, 37.),
        Rect::new(208., 32., 260., 48.),
        Rect::new(32., 114., 264., 46.),
        Rect::new(336., 114., 132., 46.),
    ];

    let mut batch = Composition::new(size, scale);
    batch.root().group(Vec2::new(17., 11.), |outer| {
        panel.draw(outer, Rect::new(19., 17., 512., 196.), |ui| {
            paint_controls(
                ui,
                &[
                    (&toggle, rects[0]),
                    (&slider, rects[1]),
                    (&mode, rects[2]),
                    (&button, rects[3]),
                    (&custom, Rect::new(148., 36., 52., 40.)),
                ],
            );
        });
    });
    assert_eq!(batch.pass_count(), 2);

    // Independent world-space reference. Paint the tracks and text before
    // all lenses, then draw the button caption above the glass.
    let [t, s, m, b] = rects.map(|r| Rect {
        x: r.x + 36.,
        y: r.y + 28.,
        ..r
    });
    let mut direct = Drawing::new(size, scale, 0);
    direct
        .scene
        .add(panel.surface(Rect::new(36., 28., 512., 196.)));
    toggle.paint_track(&mut direct.underlay, t, 1.);
    slider.paint_base(&mut direct.underlay, s);
    mode.paint_base(&mut direct.underlay, m);
    // The local circle centered at (174, 56) has a 40-point diameter.
    direct.underlay.line([190., 84.], [230., 84.], 4., line);
    direct.accents.add(toggle.thumb(t));
    direct.accents.add(slider.thumb(s));
    direct.accents.add(mode.track(m).lens(mode.motion()));
    direct.accents.add(button.surface(b));
    if changed {
        direct.accents.add(
            glass_lab::optics::Glass::new(Rect::new(190., 64., 40., 40.))
                .material(glass_lab::Profile::matte().material()),
        );
    }
    button.paint_front(&mut direct.ink, b);
    direct.ink.dot(210., 84., 3., face);
    (batch, direct)
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn translated_batch_matches_explicit_controls_at_two_scales() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut renderer = Studio::new(&gpu.device, view::RGBA);
    let mut reference = Studio::new(&gpu.device, view::RGBA);
    for model in [
        OpticalModel::Projected,
        OpticalModel::Classic,
        OpticalModel::Enhanced,
    ] {
        renderer.set_optical_model(model);
        reference.set_optical_model(model);
        for scale in [1, 2] {
            let size = (584 * scale, 252 * scale);
            let output = Capture::new(&gpu, size);
            let expected = Capture::new(&gpu, size);
            let mut first: Option<image::RgbaImage> = None;
            for changed in [false, true] {
                let (batch, direct) = frames(size, scale as f32, changed);
                renderer.draw(&gpu, output.target(), batch.drawing());
                reference.draw(&gpu, expected.target(), &direct);
                let actual = output.read(&gpu)?;
                let target = expected.read(&gpu)?;
                let diff = actual
                    .enumerate_pixels()
                    .find(|&(x, y, p)| *p != target[(x, y)]);
                assert!(
                    diff.is_none(),
                    "{model:?} {scale}x changed={changed} first mismatch {diff:?}"
                );
                if let Some(before) = first {
                    // A change elsewhere must not hide a stale or omitted control.
                    for (name, x, y) in [
                        ("toggle", 128, 84),
                        ("custom surface", 210, 84),
                        ("slider", 374, 84),
                        ("choices", 200, 165),
                        ("button", 438, 165),
                    ] {
                        let updated = ((y - 12) * scale..(y + 12) * scale).any(|j| {
                            ((x - 32) * scale..(x + 32) * scale)
                                .any(|i| actual[(i, j)] != before[(i, j)])
                        });
                        assert!(updated, "stale {name} at {model:?} {scale}x");
                    }
                }
                first = Some(actual);
            }
        }
    }
    Ok(())
}

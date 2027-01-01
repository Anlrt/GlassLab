//! A lens transfers between two local coordinate systems while separated.
#![cfg(feature = "drawing")]

use glass_lab::{
    optics::{Material, Rect, Shadow, Shape, Vec2},
    view::{self, Capture, Composition, GlassGrouping, Gpu, Ink, OpticalModel, Studio},
};
use std::io;

const SIZE: (u32, u32) = (480, 152);
const STEPS: [(i32, usize); 10] = [
    (144, 0), // overlap
    (152, 0), // contact
    (155, 0), // near contact
    (182, 0),
    (240, 0), // same position before and after the ownership change
    (240, 1),
    (298, 1),
    (325, 1),
    (328, 1),
    (336, 1),
];

fn pose(frame: &mut Composition, x: i32, owner: Option<usize>) {
    frame.reset(SIZE, 1.);
    let material = Material {
        shadow: Shadow {
            offset_y: 5.,
            blur: 6.,
            opacity: 0.55,
        },
        ..Material::clear()
    };
    frame.root().group(Vec2::new(12., 16.), |panel| {
        panel.content(|c| {
            c.fill(Rect::new(-12., -16., 480., 152.), 0., Ink(0xb9ccea, 1.));
            c.line([-12., 45.], [468., 75.], 4., Ink(0x24ad82, 1.));
        });
        for (index, anchor) in [72, 408].into_iter().enumerate() {
            panel.group(Vec2::new((anchor - 12) as f32, 60.), |cluster| {
                let parts = std::iter::once(0).chain((Some(index) == owner).then_some(x - anchor));
                cluster.glass_group(
                    GlassGrouping::Fused { distance: 18. },
                    material,
                    Shape::Capsule,
                    0,
                    parts.map(|dx| Rect::new(dx as f32 - 40., -40., 80., 80.)),
                );
            });
        }
    });
}

#[test]
fn nested_handoff_never_emits_an_exit_copy_or_loses_the_moving_lens() {
    let mut scene = Composition::new(SIZE, 1.);
    for (x, owner) in STEPS.into_iter().chain(STEPS.into_iter().rev()) {
        pose(&mut scene, x, Some(owner));
        assert_eq!(scene.pass_count(), 2);
        let groups = scene.drawing().accents.layers();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[1 - owner].parts.len(), 1);
        assert_eq!(groups[owner].parts.len(), 2);
        let lens = groups[owner].parts[1];
        assert_eq!(lens.rect.center(), Vec2::new(x as f32, 76.));
        assert_eq!(lens.material.shadow.opacity, 0.55);
    }
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn fusion_reversal_and_disjoint_handoff_preserve_the_rim_and_shadow() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut stage = Studio::new(&gpu.device, view::RGBA);
    let mut frame = Composition::new(SIZE, 1.);
    let out = Capture::new(&gpu, SIZE);
    for model in [
        OpticalModel::Projected,
        OpticalModel::Classic,
        OpticalModel::Enhanced,
    ] {
        stage.set_optical_model(model);
        let mut frames = Vec::new();
        for (x, owner) in STEPS {
            pose(&mut frame, x, Some(owner));
            stage.draw(&gpu, out.target(), frame.drawing());
            frames.push(out.read(&gpu)?);
        }
        // A stationary handoff at a safe distance from either neighbour
        // should match a single independent lens, including the shadow.
        assert!(frames[4] == frames[5], "{model:?} changed during handoff");
        pose(&mut frame, 240, None);
        stage.draw(&gpu, out.target(), frame.drawing());
        let empty = out.read(&gpu)?;
        let material = frame.drawing().accents.layers()[0].parts[0].material;
        frame.root().glass_group(
            GlassGrouping::Independent,
            material,
            Shape::Capsule,
            0,
            [Rect::new(200., 36., 80., 80.)],
        );
        stage.draw(&gpu, out.target(), frame.drawing());
        let single = out.read(&gpu)?;
        assert_ne!(single[(240, 119)], empty[(240, 119)], "missing shadow");
        // The independent and fused shader paths can round a few edge
        // samples differently. Bound total, not average, channel error.
        let error: u32 = frames[4]
            .as_raw()
            .iter()
            .zip(single.as_raw())
            .map(|(a, b)| u32::from(a.abs_diff(*b)))
            .sum();
        assert!(error <= 64, "{model:?} isolated lens error {error}");
        for ((x, owner), expected) in STEPS.into_iter().zip(frames).rev() {
            pose(&mut frame, x, Some(owner));
            stage.draw(&gpu, out.target(), frame.drawing());
            assert!(
                out.read(&gpu)? == expected,
                "{model:?} reverse at {x}, owner {owner}"
            );
        }
    }
    Ok(())
}

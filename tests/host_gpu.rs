//! Host-owned command encoder, view identity and checked frame descriptors.
#![cfg(feature = "drawing")]

use glass_lab::{
    optics::{Glass, Material, Rect, Vec2},
    view::{
        self, Backdrop, Capture, ComposeError, Compositor, Drawing, Gpu, Ink, OpticalModel, Size,
        Studio,
    },
    wgpu::*,
};
use std::io;

fn nested(size: Size) -> view::Composition {
    let mut scene = view::Composition::new(size, 1.25);
    let glass = Glass::new(Rect::new(21., 20., 144., 87.)).material(Material {
        frost: 12.,
        ..Material::clear()
    });
    scene.root().surface(glass, |panel| {
        panel.content(|c| c.line([-6., 30.], [137., 31.], 4., Ink(0x55ffd7, 1.)));
        panel.surface(Glass::new(Rect::new(34., 4., 65., 65.)), |dial| {
            dial.content(|c| c.text("One", [15., 36.], 17., Ink(0xffffff, 1.), true, 0.));
        });
        panel.group(Vec2::new(10., 10.), |anchor| {
            anchor.surface(Glass::new(Rect::new(1., 9., 78., 78.)), |popup| {
                popup.content(|c| c.dot(75., 44., 6., Ink(0xffcc11, 1.)));
            });
        });
    });
    assert_eq!(scene.pass_count(), 3);
    scene
}

fn surface(
    gpu: &Gpu,
    size: Size,
    format: TextureFormat,
    usage: TextureUsages,
    mip_level_count: u32,
) -> TextureView {
    gpu.device
        .create_texture(&TextureDescriptor {
            label: Some("Host composition test"),
            size: Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

fn clear(encoder: &mut CommandEncoder, target: &TextureView, color: Color) {
    let _pass = encoder.begin_render_pass(&RenderPassDescriptor {
        label: Some("Host backdrop update"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Clear(color),
                store: StoreOp::Store,
            },
        })],
        ..Default::default()
    });
}

fn drawing(size: Size) -> Drawing {
    let mut f = Drawing::new(size, 1.25, 2);
    f.scene.add(
        Glass::new(Rect::new(21., 20., 144., 87.)).material(Material {
            frost: 12.,
            ..Material::clear()
        }),
    );
    f.underlay
        .line([15., 50.], [158., 51.], 4., Ink(0x55ffd7, 1.));
    f.accents.add(Glass::new(Rect::new(55., 24., 65., 65.)));
    f.ink
        .text("One", [70., 60.], 17., Ink(0xffffff, 1.), true, 0.);
    let popup = f.push_layer();
    popup.scene.add(Glass::new(Rect::new(32., 39., 78., 78.)));
    popup.ink.dot(107., 83., 6., Ink(0xffcc11, 1.));
    f
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn host_frames_match_full_repaints() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut composition = Compositor::new(&gpu.device, view::RGBA)?;
    let mut full = Studio::new(&gpu.device, view::RGBA);
    let usage = TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT;
    for size in [(289, 179), (331, 217)] {
        let f = drawing(size);
        let composed = nested(size);
        let sources = [0, 1].map(|_| surface(&gpu, size, view::RGBA, usage, 1));
        let out = Capture::new(&gpu, size);
        let reference = Capture::new(&gpu, size);
        for (step, (index, revision, update)) in [
            (0, Some(0), Some(Color::BLACK)),
            (0, Some(0), None),
            (0, Some(1), Some(Color::WHITE)),
            (1, Some(1), Some(Color::BLACK)),
            (1, None, Some(Color::WHITE)),
            (1, None, Some(Color::BLACK)),
            (1, Some(1), Some(Color::WHITE)),
            (1, Some(1), None),
            (1, Some(1), None),
            (1, Some(1), None),
        ]
        .into_iter()
        .enumerate()
        {
            let model = if step == 7 {
                OpticalModel::Classic
            } else if step >= 8 {
                OpticalModel::Projected
            } else {
                OpticalModel::Enhanced
            };
            composition.set_optical_model(model);
            assert_eq!(composition.optical_model(), model);
            full.set_optical_model(model);
            if step == 8 {
                composition.release_overlay();
            } else if step == 9 {
                composition.release_targets();
            }

            let source = &sources[index];
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            if let Some(color) = update {
                clear(&mut encoder, source, color);
            }
            let backdrop = match revision {
                Some(r) => Backdrop::versioned(source, r),
                None => Backdrop::dynamic(source),
            };
            composition
                .encode(
                    &gpu.queue,
                    &mut encoder,
                    backdrop,
                    out.target(),
                    composed.drawing(),
                )
                .map_err(io::Error::other)?;
            // A host operation recorded afterwards observes the completed frame.
            encoder.copy_texture_to_texture(
                out.target().texture().as_image_copy(),
                reference.target().texture().as_image_copy(),
                out.target().texture().size(),
            );
            gpu.queue.submit([encoder.finish()]);
            let actual = reference.read(&gpu)?;
            full.draw_over(&gpu, reference.target(), &f, source, true);
            assert!(
                actual == reference.read(&gpu)?,
                "stale pixels at {size:?}, step {step}"
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn two_host_outputs_share_an_encoder_without_swapping_channels() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let bgra = TextureFormat::Bgra8UnormSrgb;
    let mut panel = Compositor::new(&gpu.device, bgra)?;
    let mut preview = Compositor::new(&gpu.device, view::RGBA)?;
    let both = TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT;
    let size = (289, 179);
    let src = surface(&gpu, size, view::RGBA, both, 1);
    let intermediate = surface(&gpu, size, bgra, both, 1);
    let out = Capture::new(&gpu, size);
    let ui = nested(size);
    let copy = Drawing::new(size, 1., 0);
    for (revision, color, expected) in [
        (0, Color::RED, [255, 0, 0, 255]),
        (1, Color::BLUE, [0, 0, 255, 255]),
    ] {
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        clear(&mut encoder, &src, color);
        panel
            .encode(
                &gpu.queue,
                &mut encoder,
                Backdrop::versioned(&src, revision),
                &intermediate,
                ui.drawing(),
            )
            .map_err(io::Error::other)?;
        preview
            .encode(
                &gpu.queue,
                &mut encoder,
                Backdrop::dynamic(&intermediate),
                out.target(),
                &copy,
            )
            .map_err(io::Error::other)?;
        gpu.queue.submit([encoder.finish()]);
        let pixels = out.read(&gpu)?;
        assert_eq!(pixels.get_pixel(288, 178).0, expected);
        assert!(pixels.pixels().any(|pixel| pixel.0 != expected));
    }
    Ok(())
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn invalid_host_frames_leave_the_encoder_usable() -> io::Result<()> {
    use ComposeError::*;
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut compositor = Compositor::new(&gpu.device, view::RGBA)?;
    let size = (64, 48);
    let mut f = Drawing::new(size, 1., 0);
    let out = Capture::new(&gpu, size);
    let target = out.target();
    let both = TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT;
    let src = surface(&gpu, size, view::RGBA, both, 1);
    let alias = src.texture().create_view(&Default::default());
    let other = (63, 47);
    let smaller = surface(&gpu, other, view::RGBA, both, 1);
    let mips = surface(&gpu, size, view::RGBA, both, 2);
    let binding = TextureUsages::TEXTURE_BINDING;
    let read_only = surface(&gpu, size, view::RGBA, binding, 1);
    let integer = surface(&gpu, size, TextureFormat::Rgba8Uint, binding, 1);
    let linear = surface(&gpu, size, TextureFormat::Rgba8Unorm, both, 1);
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    clear(&mut encoder, &src, Color::WHITE);
    let mut record = |source, dest, drawing: &Drawing| {
        compositor.encode(
            &gpu.queue,
            &mut encoder,
            Backdrop::dynamic(source),
            dest,
            drawing,
        )
    };
    f.size.0 = 0;
    assert_eq!(record(&src, target, &f), Err(EmptyFrame));
    f.size = size;
    for k in [0., -1., f32::NAN, f32::INFINITY] {
        f.scale = k;
        assert_eq!(record(&src, target, &f), Err(InvalidScale));
    }
    f.scale = 1.;
    assert_eq!(record(&src, &alias, &f), Err(AliasedTextures));
    assert_eq!(record(&mips, target, &f), Err(SourceShape));
    assert_eq!(record(&src, &mips, &f), Err(TargetShape));
    assert_eq!(
        record(&smaller, target, &f),
        Err(SourceSize {
            expected: size,
            actual: other
        })
    );
    assert_eq!(
        record(&src, &smaller, &f),
        Err(TargetSize {
            expected: size,
            actual: other
        })
    );
    assert_eq!(record(target, &src, &f), Err(SourceUsage));
    assert_eq!(record(&src, &read_only, &f), Err(TargetUsage));
    assert_eq!(
        record(&integer, target, &f),
        Err(SourceFormat(TextureFormat::Rgba8Uint))
    );
    assert_eq!(
        record(&src, &linear, &f),
        Err(TargetFormat {
            expected: view::RGBA,
            actual: TextureFormat::Rgba8Unorm
        })
    );
    record(&src, target, &f).map_err(io::Error::other)?;
    gpu.queue.submit([encoder.finish()]);
    assert!(out.read(&gpu)?.pixels().all(|p| p.0 == [255; 4]));
    Ok(())
}

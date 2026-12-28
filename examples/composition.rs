//! Run with: cargo run --release --no-default-features --features drawing --example composition -- frame.png
//! A host draws its background, adds glass and submits once. Only the small
//! standalone harness in main needs Glass Lab's GPU setup and PNG helpers.
use glass_lab::{
    optics::{Glass, Rect, Shape},
    view::{self, Backdrop, Capture, Composition, Compositor, Gpu, Ink, RGBA},
    wgpu::*,
};
use std::error::Error;

const SIZE: (u32, u32) = (960, 540);

fn controls(level: f32) -> Composition {
    let level = level.clamp(0., 1.);
    let mut scene = Composition::new(SIZE, 1.);
    let mut ui = scene.root();
    ui.content(|c| {
        c.dot(274., 70., 220., Ink(0x244588, 1.));
        c.dot(680., 520., 320., Ink(0x303378, 1.));
        c.line([0., 540.], [960., 0.], 28., Ink(0x42c8d6, 0.36));
    });
    let panel = Glass::new(Rect::new(192., 168., 576., 204.))
        .shape(Shape::Rounded(52.))
        .material(glass_lab::Profile::matte().material());
    ui.surface(panel, |panel| {
        // Coordinates in this closure are relative to the panel.
        let width = 464. * level;
        panel.content(|c| {
            let white = Ink(0xffffff, 1.);
            c.text("Volume", [56., 56.], 27., white, true, 0.);
            c.text(
                &format!("{:.0}%", level * 100.),
                [520., 56.],
                27.,
                white,
                true,
                1.,
            );
            c.fill(Rect::new(56., 122., 464., 12.), 6., Ink(0x061632, 0.65));
            c.fill(Rect::new(56., 122., width, 12.), 6., Ink(0x66ffe1, 1.));
        });
        // The clear thumb refracts the track on the panel below it.
        let x = 56. + (464. - 82.) * level;
        panel.glass(Glass::new(Rect::new(x, 95., 82., 66.)));
    });
    scene
}

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args_os()
        .nth(1)
        .unwrap_or_else(|| "frame.png".into());
    let gpu = Gpu::new(&view::instance(), None)?;
    let device = &gpu.device;
    let mut compositor = Compositor::new(device, RGBA)?;
    let target = Capture::new(&gpu, SIZE);
    let background = device
        .create_texture(&TextureDescriptor {
            label: Some("Application scene"),
            size: Extent3d {
                width: SIZE.0,
                height: SIZE.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: RGBA,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default());

    // In a windowed application, repeat this part for each frame and
    // replace the clear with your usual render pass into the source view.
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let _pass = encoder.begin_render_pass(&RenderPassDescriptor {
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &background,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(Color {
                        r: 0.005,
                        g: 0.014,
                        b: 0.05,
                        a: 1.,
                    }),
                    store: StoreOp::Store,
                },
            })],
            ..Default::default()
        });
    }
    let scene = controls(0.65);
    compositor.encode(
        &gpu.queue,
        &mut encoder,
        Backdrop::dynamic(&background),
        target.target(),
        scene.drawing(),
    )?;
    gpu.queue.submit([encoder.finish()]);
    target.save(&gpu, path)?;
    Ok(())
}

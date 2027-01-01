//! Host texture lifecycle, viewport clipping and retained middle-plane updates.
#![cfg(feature = "drawing")]

use glass_lab::{
    optics::{Glass, Rect, Vec2},
    view::{
        self, Backdrop, Capture, ComposeError, Composition, Compositor, CoverCache, Gpu, Ink, Size,
    },
    wgpu::*,
};
use std::io;

const SIZE: Size = (240, 96);
const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];

fn surface(gpu: &Gpu, size: Size, color: [u8; 4]) -> TextureView {
    let t = gpu.device.create_texture(&TextureDescriptor {
        label: Some("Cover test"),
        size: Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: view::RGBA,
        usage: TextureUsages::TEXTURE_BINDING
            | TextureUsages::COPY_DST
            | TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = t.create_view(&Default::default());
    upload(gpu, &view, &vec![color; (size.0 * size.1) as usize]);
    view
}

fn upload(gpu: &Gpu, view: &TextureView, pixels: &[[u8; 4]]) {
    let t = view.texture();
    gpu.queue.write_texture(
        t.as_image_copy(),
        bytemuck::cast_slice(pixels),
        TexelCopyBufferLayout {
            bytes_per_row: Some(t.width() * 4),
            ..Default::default()
        },
        t.size(),
    );
}

#[test]
#[ignore = "requires a graphics adapter"]
fn cache_limits_and_stale_deliveries() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let color = surface(&gpu, (4, 4), BLUE);
    let mut cache = CoverCache::new(2, 192);
    assert!(cache.insert(1, 5, &color));
    assert!(cache.insert(1, 5, &color));
    assert!(!cache.insert(1, 4, &color));
    assert!(!cache.insert(1, 5, &surface(&gpu, (4, 4), RED)));
    assert!(!cache.insert(1, 6, &surface(&gpu, (8, 8), RED)));
    assert!(!cache.insert(1, 6, Capture::new(&gpu, (4, 4)).target()));
    assert_eq!((cache.len(), cache.bytes()), (1, 64));
    assert!(cache.insert(2, 1, &color));
    assert!(cache.get(1, 5).is_some());
    assert!(cache.get(2, 2).is_none());
    assert!(cache.insert(3, 1, &color));
    assert!(cache.get(2, 1).is_none());
    assert_eq!(cache.get(1, 5).unwrap().size(), (4, 4));
    assert!(cache.insert(3, 2, &surface(&gpu, (6, 6), RED)));
    assert!(cache.get(1, 5).is_none());
    assert_eq!((cache.len(), cache.bytes()), (1, 144));
    cache.remove(3);
    assert_eq!(cache.bytes(), 0);
    assert!(!CoverCache::new(0, 1024).insert(1, 1, &color));
    assert!(!CoverCache::new(1, 0).insert(1, 1, &color));
    Ok(())
}

fn draw_cards(frame: &mut Composition, cache: &CoverCache, ids: [(u64, u64); 2], scroll: f32) {
    frame.reset(SIZE, 1.);
    let mut root = frame.root();
    root.content(|c| c.fill(Rect::new(0., 0., 240., 96.), 0., Ink(0, 1.)));
    root.glass(Glass::new(Rect::new(194., 5., 30., 30.)));
    root.group(Vec2::new(10., 10.), |group| {
        group.content(|c| {
            c.clipped(Rect::new(11., 0., 81., 40.), |c| {
                for (i, (id, revision)) in ids.into_iter().enumerate() {
                    let rect = Rect::new(52. * i as f32 - scroll, 0., 40., 40.);
                    if let Some(cover) = cache.get(id, revision) {
                        c.cover(rect, 9., cover, 1.);
                    } else {
                        c.fill(rect, 9., Ink(0xff00ff, 1.));
                    }
                }
            });
            c.dot(25., 27., 2., Ink(0xffffff, 1.));
        });
    });
    root.glass(Glass::new(Rect::new(195., 55., 30., 30.)));
    assert_eq!(frame.pass_count(), 3);
}

#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn scroll_reorder_late_replacement_and_device_recreation() -> io::Result<()> {
    let mut cache = CoverCache::new(2, 256);
    let mut frame = Composition::new(SIZE, 1.);
    for _ in 0..2 {
        let gpu = Gpu::new(&view::instance(), None)?;
        let mut renderer = Compositor::new(&gpu.device, view::RGBA)?;
        let source = surface(&gpu, SIZE, BLACK);
        let target = Capture::new(&gpu, SIZE);
        let stripe = surface(&gpu, (8, 4), RED);
        // Square destinations crop away both outer quarters. The center
        // samples the transition between blue and green with linear filtering.
        upload(
            &gpu,
            &stripe,
            &[RED, RED, BLUE, BLUE, GREEN, GREEN, RED, RED].repeat(4),
        );
        let solid = surface(&gpu, (8, 4), RED);
        assert!(cache.insert(1, 1, &stripe));
        let mut render = |cache: &CoverCache, ids, scroll| -> io::Result<image::RgbaImage> {
            draw_cards(&mut frame, cache, ids, scroll);
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            renderer
                .encode(
                    &gpu.queue,
                    &mut encoder,
                    Backdrop::versioned(&source, 1),
                    target.target(),
                    frame.drawing(),
                )
                .map_err(io::Error::other)?;
            gpu.queue.submit([encoder.finish()]);
            target.read(&gpu)
        };
        let pair = [(1, 1), (2, 1)];
        let first = render(&cache, pair, 0.)?;
        assert_eq!(first.get_pixel(20, 30).0, BLACK);
        assert_eq!(first.get_pixel(21, 30).0, BLUE);
        assert_eq!(first.get_pixel(43, 30).0, GREEN);
        assert_eq!(first.get_pixel(83, 30).0, [255, 0, 255, 255]);
        let mix = first.get_pixel(29, 30);
        assert!(mix[0] == 0 && mix[1] > 120 && mix[2] > 120);
        assert_eq!(first.get_pixel(35, 37).0, [255; 4]);
        let scrolled = render(&cache, pair, 13.)?;
        assert_eq!(scrolled.get_pixel(22, 30).0, GREEN);
        assert_eq!(scrolled.get_pixel(40, 30).0, BLACK);
        assert_eq!(scrolled.get_pixel(50, 30).0, [255, 0, 255, 255]);

        assert!(cache.insert(2, 1, &solid));
        let second = render(&cache, pair, 0.)?;
        assert_eq!(second.get_pixel(83, 30).0, RED);
        assert_eq!(second.get_pixel(62, 10).0, BLACK);
        let reversed = render(&cache, [(2, 1), (1, 1)], 0.)?;
        assert_eq!(reversed.get_pixel(21, 30).0, RED);
        assert_eq!(reversed.get_pixel(72, 30).0, BLUE);
        assert_eq!(reversed.get_pixel(94, 30).0, GREEN);
        upload(&gpu, &solid, &[BLUE; 32]);
        assert!(cache.insert(2, 2, &solid));
        assert!(!cache.insert(2, 1, &stripe));
        let updated = render(&cache, [(2, 2), (1, 1)], 0.)?;
        assert_eq!(updated.get_pixel(21, 30).0, BLUE);
        assert_eq!(updated.get_pixel(94, 30).0, GREEN);
        assert!(cache.insert(2, 3, &surface(&gpu, (8, 4), GREEN)));
        let replacement = render(&cache, [(2, 3), (1, 1)], 0.)?;
        assert_eq!(replacement.get_pixel(21, 30).0, GREEN);
        cache.clear();
        let fallback = render(&cache, pair, 0.)?;
        assert_eq!(fallback.get_pixel(21, 30).0, [255, 0, 255, 255]);
        assert_eq!(fallback.get_pixel(94, 30).0, [255, 0, 255, 255]);

        let mut alias = CoverCache::new(1, u64::MAX);
        let output = surface(&gpu, SIZE, BLACK);
        assert!(alias.insert(1, 1, &output));
        draw_cards(&mut frame, &alias, pair, 0.);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        assert_eq!(
            renderer.encode(
                &gpu.queue,
                &mut encoder,
                Backdrop::dynamic(&source),
                &output,
                frame.drawing()
            ),
            Err(ComposeError::AliasedTextures)
        );
        renderer.release_targets();
        frame.reset(SIZE, 1.);
    }
    Ok(())
}

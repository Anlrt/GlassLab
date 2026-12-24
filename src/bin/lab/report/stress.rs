//! Repeatable single-pass throughput test. No window, readback or input.
use glass_lab::{
    optics::{Glass, Material, Rect, Shape, Vec2},
    view::{Capture, Drawing, Gpu, RGBA, Size, Studio},
    wgpu::{Extent3d, PollType, TextureDescriptor, TextureDimension, TextureUsages, TextureView},
};
use std::fs::File;
use std::io::{self, Write};
use std::path::Path;
use std::time::{Duration, Instant};

const GRIDS: [(u32, u32); 4] = [(5, 2), (10, 5), (10, 10), (25, 20)];
const BATCHES: usize = 5;
const FRAMES: u32 = 8;
const SOFT_LIMIT: Duration = Duration::from_millis(600);

#[derive(Clone, Copy)]
enum Case {
    Static,
    Moving,
    ChangingBackdrop,
    ChangingTexture,
}

impl Case {
    fn label(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Moving => "moving",
            Self::ChangingBackdrop => "moving+wallpaper",
            Self::ChangingTexture => "moving+texture",
        }
    }
}

// Render the same two backgrounds as moving+wallpaper, once before warmup.
// The measured batches switch full-resolution sources already on the GPU.
fn backgrounds(gpu: &Gpu, stage: &mut Studio, size: Size) -> [TextureView; 2] {
    [0, 1].map(|key| {
        let texture = gpu.device.create_texture(&TextureDescriptor {
            label: Some("Pre-rendered stress background"),
            size: Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: RGBA,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        stage.draw(gpu, &view, &Drawing::new(size, size.1 as f32 / 1080., key));
        view
    })
}

// Fill the same fraction of each cell, with room for motion on all sides.
// Keep layout in 1080p points for both resolutions. Every tile is its own
// layer, with bounded shading costs even at the highest object count.
fn tiles(size: Size, (cols, rows): (u32, u32), case: Case, frame: u32) -> Drawing {
    let backdrop = match case {
        Case::ChangingBackdrop => frame % 2,
        _ => 0,
    };
    let mut drawing = Drawing::new(size, size.1 as f32 / 1080., backdrop);
    let cell = Vec2::new(1920. / cols as f32, 1080. / rows as f32);
    let extent = cell * 0.62;
    let edge = extent.min_element();
    let mut material = Material::clear();
    material.depth = (edge * 0.25).min(32.);
    material.shadow.blur = (edge * 0.08).min(12.);
    material.shadow.offset_y = material.shadow.blur * 0.5;
    for i in 0..cols * rows {
        let phase = i as f32 * 2.4 + frame as f32 * 0.035;
        let offset = Vec2::from_angle(phase) * 0.14;
        let cell_origin = Vec2::new((i % cols) as f32, (i / cols) as f32);
        let center = (cell_origin + Vec2::splat(0.5) + offset) * cell;
        material.frost = if i % 2 == 0 { 0. } else { 7. };
        drawing.scene.add(
            Glass::new(Rect::centered(center, extent))
                .shape(Shape::Rounded(edge * 0.22))
                .material(material),
        );
    }
    drawing
}

pub(super) fn run(gpu: &Gpu, stage: &mut Studio, out: &Path, report: &mut File) -> io::Result<()> {
    let mut csv = File::create(out.join("stress.csv"))?;
    writeln!(
        csv,
        "backend,width,height,objects,case,batches,frames_per_batch,mean_ms,slowest_batch_ms"
    )?;
    writeln!(
        report,
        "Glass Lab {} stress. Independent rounded tiles, one layer per object, one optical pass.\n\
         Fixed 1080p layout, 62% of cell width and height, half clear and half frosted.\n\
         static = forced redraw of one snapshot, moving = rebuild geometry over cached wallpaper,\n\
         moving+wallpaper = same motion plus alternating procedural wallpapers (includes generation).\n\
         moving+texture = 500 moving tiles over two alternating external GPU textures (excludes generation).\n\
         Offscreen wall time including CPU work and GPU wait per batch, no Present or VSync.\n\
         Exclude one warmup batch. Up to {BATCHES} batches of {FRAMES} frames, soft limit {} ms per case.\n\
         Timings are ms/frame. Slowest batch is a batch average, not the worst single frame.",
        env!("CARGO_PKG_VERSION"),
        SOFT_LIMIT.as_millis()
    )?;
    for size @ (width, height) in [(1920, 1080), (3840, 2160)] {
        let image = Capture::new(gpu, size);
        for grid @ (cols, rows) in GRIDS {
            let objects = cols * rows;
            for case in [Case::Static, Case::Moving, Case::ChangingBackdrop]
                .into_iter()
                .chain((objects == 500).then_some(Case::ChangingTexture))
            {
                let sources =
                    matches!(case, Case::ChangingTexture).then(|| backgrounds(gpu, stage, size));
                let mut drawing = tiles(size, grid, case, 0);
                let mut elapsed = Duration::ZERO;
                let mut slowest = Duration::ZERO;
                let mut batches = 0;
                for batch in 0..=BATCHES {
                    let start = Instant::now();
                    for i in 0..FRAMES {
                        let frame = batch as u32 * FRAMES + i;
                        if !matches!(case, Case::Static) {
                            drawing = tiles(size, grid, case, frame);
                        }
                        if let Some(sources) = &sources {
                            let content = &sources[(frame % 2) as usize];
                            stage.draw_over(gpu, image.target(), &drawing, content, true);
                        } else {
                            stage.draw(gpu, image.target(), &drawing);
                        }
                    }
                    gpu.device
                        .poll(PollType::Wait {
                            submission_index: None,
                            timeout: Some(Duration::from_secs(10)),
                        })
                        .map_err(io::Error::other)?;
                    let duration = start.elapsed();
                    if batch == 0 {
                        continue;
                    }
                    elapsed += duration;
                    slowest = slowest.max(duration);
                    batches += 1;
                    if elapsed >= SOFT_LIMIT {
                        break;
                    }
                }
                let ms_per_frame = 1000. / f64::from(FRAMES);
                let mean = elapsed.as_secs_f64() * ms_per_frame / f64::from(batches);
                let worst = slowest.as_secs_f64() * ms_per_frame;
                let name = case.label();
                writeln!(
                    report,
                    "{width}x{height} objects={objects} case={name} batches={batches} ms/frame mean={mean:.3} slowest batch={worst:.3}"
                )?;
                writeln!(
                    csv,
                    "{},{width},{height},{objects},{name},{batches},{FRAMES},{mean:.6},{worst:.6}",
                    gpu.name
                )?;
            }
        }
    }
    memory(gpu, stage, out, report)
}

fn memory(gpu: &Gpu, stage: &mut Studio, out: &Path, report: &mut File) -> io::Result<()> {
    let mut csv = File::create(out.join("memory.csv"))?;
    writeln!(
        csv,
        "backend,cycle,width,height,phase,total_allocated_bytes,total_reserved_bytes,allocations"
    )?;
    let mut unavailable = false;
    let mut snapshot = |cycle: u32, (w, h): Size, phase: &str| -> io::Result<()> {
        gpu.device
            .poll(PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(10)),
            })
            .map_err(io::Error::other)?;
        write!(csv, "{},{cycle},{w},{h},{phase}", gpu.name)?;
        if let Some(stats) = gpu.device.generate_allocator_report() {
            writeln!(
                csv,
                ",{},{},{}",
                stats.total_allocated_bytes,
                stats.total_reserved_bytes,
                stats.allocations.len()
            )
        } else {
            unavailable = true;
            writeln!(csv, ",,,")
        }
    };

    const SMALL: Size = (1280, 720);
    for cycle in 1..=3 {
        for size in [(1920, 1080), (3840, 2160), SMALL] {
            let mut drawing = tiles(size, GRIDS[0], Case::Static, 0);
            let frosted = Material {
                frost: 12.,
                ..Material::clear()
            };
            drawing
                .accents
                .add(Glass::new(Rect::new(700., 440., 520., 200.)).material(frosted));
            // Drop the output target before polling to measure retained Studio resources.
            stage.draw(gpu, Capture::new(gpu, size).target(), &drawing);
            snapshot(cycle, size, "layered")?;
            if size != SMALL {
                // Identical frost on each plane isolates storage growth with depth.
                for (depth, phase) in [(3, "depth_3"), (6, "depth_6")] {
                    while drawing.layers.len() + 2 < depth {
                        let x = 720. + 24. * drawing.layers.len() as f32;
                        drawing
                            .push_layer()
                            .scene
                            .add(Glass::new(Rect::new(x, 460., 360., 160.)).material(frosted));
                    }
                    stage.draw(gpu, Capture::new(gpu, size).target(), &drawing);
                    snapshot(cycle, size, phase)?;
                }
                drawing.layers.clear();
                stage.draw(gpu, Capture::new(gpu, size).target(), &drawing);
                snapshot(cycle, size, "back_to_two")?;
            }
            stage.release_overlay();
            snapshot(cycle, size, "after_release_overlay")?;
        }
        stage.release_targets();
        snapshot(cycle, SMALL, "after_release_targets")?;
    }
    writeln!(
        report,
        "memory.csv tracks the wgpu allocator after GPU completion, excluding the capture target.\n\
         Three cycles on one Studio: 1080p, 4K, 720p. At 1080p and 4K compare 2, 3 and 6 optical passes.\n\
         Each upper pass uses the same frost radius. Release overlay resources at each size,\n\
         then release remaining targets after 720p. Reserved blocks can persist for reuse.\n\
         These counters cover allocator-managed resources only and do not measure total VRAM."
    )?;
    if unavailable {
        writeln!(
            report,
            "Empty memory fields indicate unavailable allocator reports."
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_tiles_are_visible_and_move_identically_in_dynamic_cases() {
        for grid in GRIDS {
            let size = (3840, 2160);
            let fixed = tiles(size, grid, Case::Static, 0);
            let moving = tiles(size, grid, Case::Moving, 1);
            let changed = tiles(size, grid, Case::ChangingBackdrop, 1);
            let external = tiles(size, grid, Case::ChangingTexture, 1);
            assert_eq!(fixed.scale, 2.);
            assert_eq!(moving.backdrop, fixed.backdrop);
            assert_ne!(moving.backdrop, changed.backdrop);
            let layers = moving.scene.layers();
            assert_eq!(layers.len(), (grid.0 * grid.1) as usize);
            for (i, layer) in layers.iter().enumerate() {
                assert_eq!(layer.parts.len(), 1);
                let rect = layer.parts[0].rect;
                assert_eq!(rect, changed.scene.layers()[i].parts[0].rect);
                assert_eq!(rect, external.scene.layers()[i].parts[0].rect);
                assert_ne!(rect, fixed.scene.layers()[i].parts[0].rect);
                assert!(rect.x >= 0. && rect.x + rect.width <= 1920.);
                assert!(rect.y >= 0. && rect.y + rect.height <= 1080.);
            }
        }
    }
}

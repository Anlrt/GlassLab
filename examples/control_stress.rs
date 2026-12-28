//! Offscreen throughput of 10 to 500 independently animated glass switches.
//! Run with: cargo run --release --no-default-features --features drawing --example control_stress
//!
//! CSV on stdout. host_us measures input, simulation and composition per
//! frame. wall_ms includes those plus encoding, submission and a GPU wait
//! every four frames. It measures throughput, not latency or GPU-only time.
//! No window, presentation, image readback or performance threshold.
use glass_lab::{
    controls::{GlassSwitch, Paint, paint_controls},
    optics::{Material, Rect, Vec2},
    view::{self, Capture, Composition, Gpu, RGBA, Studio},
    wgpu::PollType,
};
use std::io;
use std::time::{Duration, Instant};

const SIZE: (u32, u32) = (1920, 1080);
const WARMUP: usize = 3;
const BATCHES: usize = 20;
const FRAMES: usize = 4;
const DT: f32 = 1. / 60.;

fn csv_field(raw: &str) -> String {
    format!(
        "\"{}\"",
        raw.trim().replace('"', "\"\"").replace(['\r', '\n'], " ")
    )
}

fn measure<const N: usize>(
    columns: usize,
    gpu: &Gpu,
    studio: &mut Studio,
    target: &Capture,
) -> io::Result<()> {
    // Keep pixel coverage per switch constant at every load. Even the densest
    // grid leaves room for the expanding lens and its short shadow.
    let rows = N.div_ceil(columns);
    let cell = Vec2::new(SIZE.0 as f32 / columns as f32, SIZE.1 as f32 / rows as f32);
    let size = Vec2::new(414., 148.) * 0.12;
    let bounds: [Rect; N] = std::array::from_fn(|i| {
        let at = Vec2::new((i % columns) as f32, (i / columns) as f32);
        Rect::centered((at + Vec2::splat(0.5)) * cell, size)
    });
    let mut glass = Material::clear();
    glass.shadow.blur = 1.5;
    glass.shadow.offset_y = 1.;
    let mut switches: Vec<_> = (0..N)
        .map(|i| GlassSwitch::new(i % 2 == 0).material(glass))
        .collect();
    let mut host = Duration::ZERO;
    let mut wall = Duration::ZERO;
    let mut passes = 0;
    let mut scene = Composition::new(SIZE, 1.);
    for batch in 0..WARMUP + BATCHES {
        let start = Instant::now();
        let mut cpu = Duration::ZERO;
        for frame in 0..FRAMES {
            let tick = Instant::now();
            // Reverse before settling so every lens is in motion throughout.
            let reverse = (batch * FRAMES + frame).is_multiple_of(12);
            for switch in &mut switches {
                if reverse {
                    switch.set_value(!switch.value());
                }
                switch.step(DT);
            }
            scene.reset(SIZE, 1.);
            let peers: [(&dyn Paint, Rect); N] =
                std::array::from_fn(|i| (&switches[i] as &dyn Paint, bounds[i]));
            paint_controls(&mut scene.root(), &peers);
            cpu += tick.elapsed();
            passes = scene.pass_count();
            assert_eq!(passes, 2, "one track layer and one shared lens layer");
            studio.draw(gpu, target.target(), scene.drawing());
        }
        gpu.device
            .poll(PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(10)),
            })
            .map_err(io::Error::other)?;
        if batch >= WARMUP {
            wall += start.elapsed();
            host += cpu;
        }
    }
    let frames = BATCHES * FRAMES;
    let adapter = gpu.adapter.get_info();
    let driver = format!("{} {}", adapter.driver, adapter.driver_info);
    println!(
        "{},{},{},{N},{passes},{frames},{:.3},{:.4},{},{},switches-v1",
        gpu.name,
        SIZE.0,
        SIZE.1,
        host.as_secs_f64() * 1e6 / frames as f64,
        wall.as_secs_f64() * 1e3 / frames as f64,
        csv_field(&adapter.name),
        csv_field(&driver)
    );
    Ok(())
}

fn main() -> io::Result<()> {
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, RGBA);
    let target = Capture::new(&gpu, SIZE);
    println!("backend,width,height,controls,passes,frames,host_us,wall_ms,adapter,driver,workload");
    measure::<10>(5, &gpu, &mut studio, &target)?;
    measure::<50>(10, &gpu, &mut studio, &target)?;
    measure::<100>(10, &gpu, &mut studio, &target)?;
    measure::<500>(25, &gpu, &mut studio, &target)
}

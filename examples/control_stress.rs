//! Offscreen throughput of 10 to 500 independently animated glass switches.
//! Run with: cargo run --release --no-default-features --features drawing --example control_stress
//! Append -- --declarative for the same GPU workload through Ui, or
//! -- --host-only to time both implementations without a device.
//!
//! CSV on stdout. host_us measures input, simulation and composition per
//! frame. wall_ms includes those plus encoding, submission and a GPU wait
//! every four frames. It measures throughput, not latency or GPU-only time.
//! No window, presentation, image readback or performance threshold.
use glass_lab::{
    controls::{GlassSwitch, Paint, paint_controls},
    optics::{Material, Rect, Vec2},
    ui::{Node, Ui},
    view::{self, Capture, Composition, Gpu, RGBA, Studio},
    wgpu::PollType,
};
use std::io;
use std::time::{Duration, Instant};

const SIZE: (u32, u32) = (1920, 1080);
const WARMUP: usize = 3;
const BATCHES: usize = 20;
const FRAMES: usize = 4;
const REVERSE: usize = 12;
const DT: f32 = 1. / 60.;
const HEADER: &str =
    "backend,width,height,controls,passes,frames,host_us,wall_ms,adapter,driver,workload";

fn csv_field(raw: &str) -> String {
    format!(
        "\"{}\"",
        raw.trim().replace('"', "\"\"").replace(['\r', '\n'], " ")
    )
}

struct Grid<const N: usize> {
    bounds: [Rect; N],
    glass: Material,
}

impl<const N: usize> Grid<N> {
    fn new(columns: usize) -> Self {
        // Keep pixel coverage per switch constant at every load.
        let rows = N.div_ceil(columns);
        let cell = Vec2::new(SIZE.0 as f32 / columns as f32, SIZE.1 as f32 / rows as f32);
        let size = Vec2::new(414., 148.) * 0.12;
        let bounds = std::array::from_fn(|i| {
            let at = Vec2::new((i % columns) as f32, (i / columns) as f32);
            Rect::centered((at + Vec2::splat(0.5)) * cell, size)
        });
        let mut glass = Material::clear();
        glass.shadow.blur = 1.5;
        glass.shadow.offset_y = 1.;
        Self { bounds, glass }
    }

    fn switch(&self, i: usize, inverted: bool) -> GlassSwitch {
        GlassSwitch::new(i.is_multiple_of(2) ^ inverted).material(self.glass)
    }

    fn sync(&self, ui: &mut Ui<'static, usize>, inverted: bool) {
        ui.sync(
            (0..N).map(|i| Node::new(i, self.bounds[i], self.switch(i, inverted))),
            false,
        );
    }
}

enum Controls {
    Explicit(Vec<GlassSwitch>),
    Declarative(Ui<'static, usize>),
}

struct Run {
    controls: Controls,
    scene: Composition,
    host: Duration,
}

impl Run {
    fn new<const N: usize>(grid: &Grid<N>, declarative: bool) -> Self {
        let controls = if declarative {
            let mut ui = Ui::default();
            grid.sync(&mut ui, false);
            Controls::Declarative(ui)
        } else {
            Controls::Explicit((0..N).map(|i| grid.switch(i, false)).collect())
        };
        Self {
            controls,
            scene: Composition::new(SIZE, 1.),
            host: Duration::ZERO,
        }
    }

    fn frame<const N: usize>(&mut self, grid: &Grid<N>, frame: usize) {
        let tick = Instant::now();
        // Reverse before settling so every lens is in motion throughout.
        let reverse = frame.is_multiple_of(REVERSE);
        self.scene.reset(SIZE, 1.);
        match &mut self.controls {
            Controls::Explicit(switches) => {
                for switch in &mut *switches {
                    if reverse {
                        switch.set_value(!switch.value());
                    }
                    switch.step(DT);
                }
                let peers: [(&dyn Paint, Rect); N] =
                    std::array::from_fn(|i| (&switches[i] as &dyn Paint, grid.bounds[i]));
                paint_controls(&mut self.scene.root(), &peers);
            }
            Controls::Declarative(ui) => {
                if reverse {
                    grid.sync(ui, (frame / REVERSE).is_multiple_of(2));
                }
                ui.step(DT);
                ui.paint(&mut self.scene.root());
            }
        }
        let elapsed = tick.elapsed();
        if frame >= WARMUP * FRAMES {
            self.host += elapsed;
        }
        assert_eq!(
            self.scene.pass_count(),
            2,
            "one track layer and one shared lens layer"
        );
    }
}

fn compare_host<const N: usize>(grid: &Grid<N>) {
    // Two measured reversal periods, with each implementation going first
    // once on a sync frame. Keep parity checks out of both timings.
    const SAMPLES: usize = 2 * REVERSE;
    let mut explicit = Run::new(grid, false);
    let mut declarative = Run::new(grid, true);
    for frame in 0..WARMUP * FRAMES + SAMPLES {
        if (frame + frame / REVERSE).is_multiple_of(2) {
            explicit.frame(grid, frame);
            declarative.frame(grid, frame);
        } else {
            declarative.frame(grid, frame);
            explicit.frame(grid, frame);
        }
        let (Controls::Explicit(switches), Controls::Declarative(ui)) =
            (&explicit.controls, &declarative.controls)
        else {
            unreachable!()
        };
        let a = explicit.scene.drawing().accents.layers();
        let b = declarative.scene.drawing().accents.layers();
        assert_eq!((a.len(), b.len()), (N, N));
        for (i, switch) in switches.iter().enumerate() {
            let other = ui.get::<GlassSwitch>(i).expect("missing switch");
            assert_eq!(switch.value(), other.value());
            assert_eq!(switch.position(), other.position());
            assert_eq!(switch.deformation(), other.deformation());
            assert_eq!(a[i].parts[0].rect, b[i].parts[0].rect);
        }
    }
    for (name, run) in [("explicit", explicit), ("declarative", declarative)] {
        println!(
            "HOST,{},{},{N},{},{SAMPLES},{:.3},,,,switches-v1,{name}",
            SIZE.0,
            SIZE.1,
            run.scene.pass_count(),
            run.host.as_secs_f64() * 1e6 / SAMPLES as f64
        );
    }
}

fn measure<const N: usize>(
    columns: usize,
    gpu: &Gpu,
    studio: &mut Studio,
    target: &Capture,
    declarative: bool,
) -> io::Result<()> {
    let grid = Grid::<N>::new(columns);
    let mut run = Run::new(&grid, declarative);
    let mut wall = Duration::ZERO;
    for batch in 0..WARMUP + BATCHES {
        let start = Instant::now();
        for frame in 0..FRAMES {
            run.frame(&grid, batch * FRAMES + frame);
            studio.draw(gpu, target.target(), run.scene.drawing());
        }
        gpu.device
            .poll(PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(10)),
            })
            .map_err(io::Error::other)?;
        if batch >= WARMUP {
            wall += start.elapsed();
        }
    }
    let frames = BATCHES * FRAMES;
    let adapter = gpu.adapter.get_info();
    let driver = format!("{} {}", adapter.driver, adapter.driver_info);
    println!(
        "{},{},{},{N},{},{frames},{:.3},{:.4},{},{},switches-v1{}",
        gpu.name,
        SIZE.0,
        SIZE.1,
        run.scene.pass_count(),
        run.host.as_secs_f64() * 1e6 / frames as f64,
        wall.as_secs_f64() * 1e3 / frames as f64,
        csv_field(&adapter.name),
        csv_field(&driver),
        if declarative { ",declarative" } else { "" }
    );
    Ok(())
}

fn main() -> io::Result<()> {
    let usage = "Usage: control_stress [--host-only | --declarative]";
    let args: Vec<_> = std::env::args().skip(1).collect();
    let declarative = match args.as_slice() {
        [] => false,
        [arg] if arg == "--declarative" => true,
        [arg] if arg == "--host-only" => {
            println!("{HEADER},implementation");
            compare_host(&Grid::<10>::new(5));
            compare_host(&Grid::<50>::new(10));
            compare_host(&Grid::<100>::new(10));
            compare_host(&Grid::<500>::new(25));
            return Ok(());
        }
        [arg] if arg == "--help" || arg == "-h" => {
            println!("{usage}");
            return Ok(());
        }
        _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, usage)),
    };
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, RGBA);
    let target = Capture::new(&gpu, SIZE);
    println!(
        "{HEADER}{}",
        if declarative { ",implementation" } else { "" }
    );
    measure::<10>(5, &gpu, &mut studio, &target, declarative)?;
    measure::<50>(10, &gpu, &mut studio, &target, declarative)?;
    measure::<100>(10, &gpu, &mut studio, &target, declarative)?;
    measure::<500>(25, &gpu, &mut studio, &target, declarative)
}

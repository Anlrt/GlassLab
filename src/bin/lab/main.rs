#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod draw;
mod fluid;
mod model;
mod pad;
mod report;
use glass_lab::{
    Profile,
    optics::Vec2,
    view::{self, Gpu, Studio},
    wgpu::{CurrentSurfaceTexture, PresentMode, Surface, SurfaceConfiguration},
};
use model::{Hit, Lab};
use pad::{Action, Pad};
use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{ElementState, MouseButton, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{CursorIcon, Fullscreen, Window, WindowId},
};

fn read_profile(path: &Path) -> io::Result<Profile> {
    Profile::read(std::fs::File::open(path)?)
}
struct View {
    window: Arc<Window>,
    instance: glass_lab::wgpu::Instance,
    surface: Surface<'static>,
    config: SurfaceConfiguration,
    gpu: Gpu,
    studio: Studio,
    lab: Lab,
    focus: bool,
    occluded: bool,
    pad: Option<Pad>,
    last_poll: Instant,
    last: Option<Instant>,
    toast_clock: Instant,
    start: Instant,
    frames: u32,
    previous: bool,
    timing: Option<(bool, usize)>,
}
impl View {
    fn new(el: &ActiveEventLoop, smoke: bool) -> io::Result<Self> {
        let mut initial = LogicalSize::new(1360., 800.);
        if let Some(monitor) = el.primary_monitor() {
            let size = monitor.size().to_logical::<f64>(monitor.scale_factor());
            let k = (size.width * 0.94 / 1360.)
                .min(size.height * 0.86 / 800.)
                .min(1.);
            initial = LogicalSize::new(1360. * k, 800. * k);
        }
        let attrs = Window::default_attributes()
            .with_title("Glass Lab")
            .with_inner_size(initial)
            .with_min_inner_size(LogicalSize::new(720., 450.))
            .with_visible(!smoke);
        #[cfg(windows)]
        let attrs = {
            use winit::{
                dpi::PhysicalSize,
                platform::windows::{IconExtWindows, WindowAttributesExtWindows},
                window::Icon,
            };
            attrs
                .with_window_icon(Icon::from_resource(1, Some(PhysicalSize::new(32, 32))).ok())
                .with_taskbar_icon(Icon::from_resource(1, Some(PhysicalSize::new(64, 64))).ok())
        };
        let window = Arc::new(el.create_window(attrs).map_err(io::Error::other)?);
        let instance = view::instance();
        let surface = instance
            .create_surface(window.clone())
            .map_err(io::Error::other)?;
        let gpu = Gpu::new(&instance, Some(&surface))?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or_else(|| io::Error::other("No compatible display format"))?;
        config.format = config.format.add_srgb_suffix();
        config.present_mode = PresentMode::AutoVsync;
        surface.configure(&gpu.device, &config);
        let studio = Studio::new(&gpu.device, config.format);
        let mut lab = Lab::new((config.width, config.height));
        if !smoke
            && let Some(local) = std::env::var_os("LOCALAPPDATA")
            && let Ok(profile) = read_profile(&PathBuf::from(local).join("GlassLab/material.json"))
        {
            lab.set_profile(profile);
        }
        let now = Instant::now();
        Ok(Self {
            window,
            instance,
            surface,
            config,
            gpu,
            studio,
            lab,
            focus: false,
            occluded: false,
            pad: (!smoke).then(Pad::new),
            last_poll: now,
            toast_clock: now,
            last: None,
            start: now,
            frames: 0,
            previous: false,
            timing: None,
        })
    }
    fn repaint(&mut self) -> io::Result<bool> {
        if self.occluded {
            return Ok(false);
        }
        let now = Instant::now();
        // The idle interval belongs to the preceding still frame. Charging
        // it to a new gesture would skip the start of the spring response.
        let dt = self.last.map_or(0., |time| (now - time).as_secs_f32());
        let timing = self
            .lab
            .playing()
            .then_some((self.lab.layered, self.lab.active));
        if timing.is_none() || self.timing != timing {
            self.start = now;
            self.frames = 0;
            self.lab.fps = 0;
        }
        self.timing = timing;
        let moving = self.lab.update(dt.min(0.04));
        self.last = moving.then_some(now);
        let frame = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(t) | CurrentSurfaceTexture::Suboptimal(t) => t,
            CurrentSurfaceTexture::Lost | CurrentSurfaceTexture::Outdated => {
                self.surface = self
                    .instance
                    .create_surface(self.window.clone())
                    .map_err(io::Error::other)?;
                self.surface.configure(&self.gpu.device, &self.config);
                self.window.request_redraw();
                return Ok(false);
            }
            CurrentSurfaceTexture::Timeout => {
                self.window.request_redraw();
                return Ok(false);
            }
            CurrentSurfaceTexture::Occluded => return Ok(false),
            CurrentSurfaceTexture::Validation => {
                return Err(io::Error::other("Surface validation error"));
            }
        };
        let target = frame.texture.create_view(&Default::default());
        let snapshot = self.lab.draw(&self.gpu.name);
        self.studio.draw(&self.gpu, &target, &snapshot);
        self.window.pre_present_notify();
        self.gpu.queue.present(frame);
        self.frames += 1;
        if self.start.elapsed().as_secs_f32() >= 0.65 {
            self.lab.fps = if self.lab.playing() {
                (self.frames as f32 / self.start.elapsed().as_secs_f32()).round() as u32
            } else {
                0
            };
            self.start = now;
            self.frames = 0;
        }
        if moving {
            self.window.request_redraw();
        }
        Ok(true)
    }
    fn drop_file(&mut self, file: &Path) {
        if file
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        {
            match read_profile(file) {
                Ok(v) => {
                    self.lab.set_profile(v);
                    self.lab.message("Профиль загружен");
                }
                Err(_) => self.lab.message("Не удалось прочитать профиль"),
            }
        } else if self.studio.photo(file).is_ok() {
            self.lab.photo = true;
            self.lab.backdrop = 3;
        } else {
            self.lab
                .message("Выберите изображение PNG, JPEG или профиль JSON");
        }
    }
    fn keyboard(&mut self, code: KeyCode) {
        use KeyCode::*;
        let l = &mut self.lab;
        if l.help {
            l.help = false;
            return;
        }
        match code {
            Digit1 | Digit2 | Digit3 => l.activate(Hit::Tab(if code == Digit1 {
                0
            } else if code == Digit2 {
                1
            } else {
                2
            })),
            Space => l.activate(Hit::Auto),
            KeyP => l.command(Action::Freeze),
            Period => l.command(Action::Step),
            Digit4 => l.activate(Hit::Tab(3)),
            KeyF => l.activate(Hit::Wallpaper),
            KeyL => l.command(Action::ToggleLayers),
            KeyR => l.activate(Hit::Reset),
            KeyS => l.save(),
            KeyM => l.activate(Hit::Mode(!l.profile.frosted)),
            F1 | Slash => l.activate(Hit::Help),
            F11 => l.activate(Hit::Fullscreen),
            Tab => l.activate(Hit::Hide),
            Escape if l.fullscreen && !l.hidden => l.activate(Hit::Fullscreen),
            Escape => l.command(Action::Back),
            Enter => l.command(Action::Confirm),
            ArrowLeft => l.command(Action::Left),
            ArrowRight => l.command(Action::Right),
            ArrowUp => l.command(Action::Up),
            ArrowDown => l.command(Action::Down),
            _ => {}
        }
    }
    fn pointer(&mut self, x: f64, y: f64) {
        let pos = Vec2::new(x as f32, y as f32) / self.lab.layout.scale;
        self.lab.move_to(pos);
        let icon = if self.lab.drag.is_some() {
            CursorIcon::Grabbing
        } else {
            match self.lab.hit(pos) {
                Some(Hit::Lens | Hit::Switch | Hit::Menu) => CursorIcon::Grab,
                Some(_) => CursorIcon::Pointer,
                None => CursorIcon::Default,
            }
        };
        self.window.set_cursor(icon);
    }
    fn refresh(&mut self) {
        self.last.get_or_insert_with(Instant::now);
        if self.lab.fullscreen != self.previous {
            self.previous = self.lab.fullscreen;
            self.window
                .set_fullscreen(self.lab.fullscreen.then_some(Fullscreen::Borderless(None)));
        }
        if !self.lab.playing() {
            self.lab.fps = 0;
        }
        self.window.request_redraw();
    }
}

#[derive(Default)]
struct App {
    view: Option<View>,
    smoke: bool,
    failure: Option<io::Error>,
}
impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.view.is_some() {
            return;
        }
        let result = View::new(el, self.smoke).and_then(|mut v| {
            if self.smoke {
                v.lab.activate(Hit::Tab(1));
                v.lab.update(1. / 60.);
                if !v.repaint()? {
                    return Err(io::Error::other("Hidden frame was skipped"));
                }
                v.gpu.wait();
                // Optionally exercise the real drop and redraw path with a known test image.
                if let Some(path) = std::env::args_os().nth(2) {
                    v.drop_file(Path::new(&path));
                    if !v.lab.photo || !v.repaint()? {
                        return Err(io::Error::other("Photo test failed"));
                    }
                    v.gpu.wait();
                }
                el.exit();
            } else {
                v.refresh();
            }
            self.view = Some(v);
            Ok(())
        });
        if let Err(e) = result {
            self.failure = Some(e);
            el.exit();
        }
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(v) = &mut self.view else { return };
        match event {
            WindowEvent::CloseRequested => {
                el.exit();
                return;
            }
            WindowEvent::Resized(sz) => {
                if sz.width == 0 || sz.height == 0 {
                    v.occluded = true;
                    v.last = None;
                    return;
                }
                v.occluded = false;
                v.config.width = sz.width;
                v.config.height = sz.height;
                v.surface.configure(&v.gpu.device, &v.config);
                v.lab.resize((sz.width, sz.height));
            }
            WindowEvent::Occluded(hide) => {
                v.occluded = hide;
                v.last = None;
            }
            WindowEvent::Focused(f) => {
                v.focus = f;
                if !f {
                    v.lab.cancel_drag();
                    if let Some(pad) = v.pad.as_mut() {
                        pad.poll(false);
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(err) = v.repaint() {
                    self.failure = Some(err);
                    el.exit();
                }
                return;
            }
            WindowEvent::CursorMoved { position, .. } => v.pointer(position.x, position.y),
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                if state.is_pressed() {
                    v.lab.press()
                } else {
                    v.lab.release();
                    v.window.set_cursor(CursorIcon::Default);
                }
            }
            WindowEvent::Touch(t) => {
                v.pointer(t.location.x, t.location.y);
                match t.phase {
                    TouchPhase::Started => v.lab.press(),
                    TouchPhase::Ended => v.lab.release(),
                    TouchPhase::Cancelled => v.lab.cancel_drag(),
                    _ => {}
                }
            }
            WindowEvent::DroppedFile(path) => v.drop_file(&path),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if let PhysicalKey::Code(code) = event.physical_key
                    && (!event.repeat
                        || matches!(
                            code,
                            KeyCode::ArrowRight
                                | KeyCode::ArrowLeft
                                | KeyCode::ArrowUp
                                | KeyCode::ArrowDown
                        ))
                {
                    v.keyboard(code);
                }
            }
            _ => return,
        }
        v.refresh();
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let Some(v) = &mut self.view else { return };
        if v.occluded {
            el.set_control_flow(ControlFlow::Wait);
            return;
        }
        let now = Instant::now();
        let gap = Duration::from_millis(if v.lab.pad && v.focus { 9 } else { 250 });
        if now >= v.last_poll + gap {
            if let Some(p) = v.pad.as_mut() {
                let keys = p.poll(v.focus);
                let connection_changed = v.lab.pad != p.connected();
                v.lab.pad = p.connected();
                if connection_changed || !keys.is_empty() {
                    for action in keys {
                        v.lab.command(action);
                    }
                    v.refresh();
                }
            }
            v.last_poll = now;
        }
        if v.lab.message_time > 0. {
            v.lab.message_time -= (now - v.toast_clock).as_secs_f32();
            if v.lab.message_time <= 0. {
                v.window.request_redraw();
            }
        }
        v.toast_clock = now;
        el.set_control_flow(ControlFlow::WaitUntil(v.last_poll + gap));
    }
}
fn run() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let flag = args.next().unwrap_or_default();
    let mode = flag.to_str().unwrap_or("");
    if matches!(mode, "--preview" | "--sequence" | "--bench") {
        let path = args
            .next()
            .ok_or_else(|| io::Error::other("Expected output folder"))?;
        return report::run(mode, Path::new(&path));
    }
    if mode.starts_with("--") && mode != "--smoke" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Unknown option {mode}. Expected --preview, --sequence, --bench or --smoke"),
        ));
    }
    let mut app = App {
        smoke: mode == "--smoke",
        ..Default::default()
    };
    EventLoop::new()
        .map_err(io::Error::other)?
        .run_app(&mut app)
        .map_err(io::Error::other)?;
    app.failure.map_or(Ok(()), Err)
}
fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}

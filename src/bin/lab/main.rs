#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod draw;
mod fluid;
mod inspector;
mod live;
mod menu;
mod model;
mod pad;
mod quick;
mod recovery;
mod report;
mod selectors;
mod showcase;
mod timing;
use glass_lab::{
    Profile,
    optics::{Appearance, Vec2},
    view::{Gpu, Studio},
    wgpu::CurrentSurfaceTexture,
};
use model::{Hit, Lab};
use pad::{Action, Pad};
use recovery::{Graphics, Retry};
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
    graphics: Option<Graphics>,
    photo_path: Option<PathBuf>,
    suspended: bool,
    minimized: bool,
    lab: Lab,
    focus: bool,
    occluded: bool,
    pad: Option<Pad>,
    last_poll: Instant,
    last: Option<Instant>,
    release_overlay_at: Option<Instant>,
    retry: Retry,
    toast_clock: Option<Instant>,
    previous: bool,
    fps: timing::Fps,
    trace: Option<timing::FrameLog>,
}
impl View {
    fn new(el: &ActiveEventLoop, hidden: bool, interactive: bool) -> io::Result<Self> {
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
            .with_visible(!hidden);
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
        let sz = window.inner_size();
        let size = (sz.width.max(1), sz.height.max(1));
        let graphics = Graphics::new(&window, size)?;
        let mut lab = Lab::new(size);
        lab.quick.metrics = Some(graphics.studio.text_metrics().clone());
        lab.extended_nav = interactive;
        if interactive
            && let Some(local) = std::env::var_os("LOCALAPPDATA")
            && let Ok(profile) = read_profile(&PathBuf::from(local).join("GlassLab/material.json"))
        {
            lab.set_profile(profile);
        }
        let now = Instant::now();
        Ok(Self {
            window,
            graphics: Some(graphics),
            photo_path: None,
            suspended: false,
            minimized: false,
            lab,
            focus: false,
            occluded: false,
            pad: interactive.then(Pad::new),
            last_poll: now,
            toast_clock: None,
            last: None,
            release_overlay_at: None,
            retry: Retry::default(),
            previous: false,
            fps: Default::default(),
            trace: None,
        })
    }
    fn inactive(&self) -> bool {
        self.suspended || self.minimized || self.occluded
    }
    fn stop_clock(&mut self) {
        self.last = None;
        if let Some(log) = self.trace.as_mut() {
            log.interrupt();
        }
        self.fps = Default::default();
        self.lab.fps = 0;
    }
    fn trim(&mut self) {
        self.stop_clock();
        self.release_overlay_at = None;
        if let Some(g) = &mut self.graphics {
            g.live.release_frame();
            g.studio.release_targets();
            g.reconfigure = true;
        }
    }
    fn suspend(&mut self) {
        self.suspended = true;
        self.lab.cancel_drag();
        self.stop_clock();
        self.graphics = None;
    }
    fn resume(&mut self) {
        self.suspended = false;
        self.stop_clock();
        self.refresh();
    }
    fn repaint(&mut self) -> io::Result<bool> {
        if self.inactive() || self.retry.waiting(Instant::now()) {
            return Ok(false);
        }
        match self.try_frame() {
            Ok(presented) => {
                if presented {
                    self.retry = Retry::default();
                }
                Ok(presented)
            }
            Err(err) => {
                // Release the old swap chain before opening another on the same HWND.
                self.graphics = None;
                self.stop_clock();
                self.retry.failed(Instant::now(), err)?;
                Ok(false)
            }
        }
    }
    fn try_frame(&mut self) -> io::Result<bool> {
        if self.graphics.is_none() {
            let mut graphics = Graphics::new(&self.window, self.lab.layout.size)?;
            if let Some(path) = self.photo_path.as_ref()
                && graphics.studio.photo(path).is_err()
            {
                self.photo_path = None;
                self.lab.photo = false;
                if self.lab.backdrop == 3 {
                    self.lab.backdrop = 0;
                }
                self.lab.message("Не удалось восстановить изображение");
            }
            self.graphics = Some(graphics);
        }
        let g = self.graphics.as_mut().unwrap();
        g.prepare(self.lab.layout.size)?;
        let now = Instant::now();
        let acquire = self.trace.as_ref().map(|_| Instant::now());
        let frame = match g.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(t) => t,
            CurrentSurfaceTexture::Suboptimal(t) => {
                g.reconfigure = true;
                t
            }
            CurrentSurfaceTexture::Outdated => {
                g.reconfigure = true;
                self.retry.defer(Instant::now(), false);
                return Ok(false);
            }
            CurrentSurfaceTexture::Lost => return Err(io::Error::other("Surface lost")),
            CurrentSurfaceTexture::Timeout => {
                self.retry.defer(Instant::now(), false);
                return Ok(false);
            }
            CurrentSurfaceTexture::Occluded => {
                self.stop_clock();
                self.retry.defer(Instant::now(), true);
                return Ok(false);
            }
            CurrentSurfaceTexture::Validation => {
                return Err(io::Error::other("Surface validation error"));
            }
        };
        let acquired = acquire.map(|_| Instant::now());
        // Do not advance an unseen frame on acquisition failure. Keep the
        // original start-to-start clock for successfully presented frames.
        let dt = self.last.map_or(0., |time| (now - time).as_secs_f32());
        let moving = self.lab.update(dt);
        self.last = moving.then_some(now);
        let target = frame.texture.create_view(&Default::default());
        if g.studio.optical_model() != self.lab.optical_model {
            g.studio.set_optical_model(self.lab.optical_model);
            // A mixed interval cannot be attributed to either shader.
            if let Some(log) = self.trace.as_mut() {
                log.interrupt();
            }
            self.fps = Default::default();
            self.lab.fps = 0;
        }
        let snapshot = self.lab.draw(&g.gpu.name);
        if !snapshot.is_layered() {
            self.release_overlay_at
                .get_or_insert(now + Duration::from_secs(3));
        } else {
            self.release_overlay_at = None;
        }
        if self.lab.active == showcase::INDEX {
            let mut encoder = g.gpu.device.create_command_encoder(&Default::default());
            g.live.set_palette(self.lab.show.palette);
            let (src, changed) = g.live.encode_frame(
                &g.gpu.device,
                &g.gpu.queue,
                &mut encoder,
                snapshot.size,
                self.lab.show.seconds as f32,
            );
            g.studio
                .encode_over(&g.gpu, &mut encoder, &target, &snapshot, src, changed);
            g.gpu.queue.submit([encoder.finish()]);
        } else {
            g.live.release_frame();
            g.studio.draw(&g.gpu, &target, &snapshot);
        }
        g.check()?;
        self.window.pre_present_notify();
        let submitted = acquired.map(|_| Instant::now());
        g.gpu.queue.present(frame);
        g.check()?;
        let presented = Instant::now();
        self.lab.fps = self.fps.presented(&self.lab, presented);
        if let (Some(log), Some(a), Some(b), Some(c)) =
            (&mut self.trace, acquire, acquired, submitted)
        {
            log.presented(a, b, c, presented);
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
        } else if self
            .graphics
            .as_mut()
            .is_some_and(|g| g.studio.photo(file).is_ok())
        {
            self.photo_path = Some(file.to_owned());
            self.lab.photo = true;
            self.lab.backdrop = 3;
            if self.lab.active == showcase::INDEX {
                self.lab.activate(Hit::Tab(0));
                self.lab.message("Фотография открыта в сцене «Линза»");
            }
        } else {
            self.lab
                .message("Выберите изображение PNG, JPEG или профиль JSON");
        }
    }
    // Returning false skips the entire refresh path, including any wakeup of
    // the simulation. Only directional navigation supports typematic input.
    fn keyboard(l: &mut Lab, code: KeyCode, repeat: bool) -> bool {
        use KeyCode::*;
        if repeat && !matches!(code, ArrowLeft | ArrowRight | ArrowUp | ArrowDown) {
            return false;
        }
        // Presentation shortcuts must keep pointer capture, the current
        // input modality and even an open help sheet intact.
        if matches!(code, KeyC | KeyT) {
            let status = if code == KeyC {
                l.appearance.increase_contrast ^= true;
                if l.appearance.increase_contrast {
                    "Повышенная контрастность включена"
                } else {
                    "Обычная контрастность"
                }
            } else {
                l.appearance.reduce_transparency ^= true;
                if l.appearance.reduce_transparency {
                    "Прозрачность уменьшена"
                } else {
                    "Обычная прозрачность"
                }
            };
            if !l.help {
                l.message(status);
            }
            return true;
        }
        l.pad_focus = false;
        l.key_focus = matches!(
            code,
            ArrowUp | ArrowDown | ArrowLeft | ArrowRight | Enter | Escape
        );
        if l.help {
            l.help = false;
            return true;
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
            Digit5 => l.activate(Hit::Tab(4)),
            Digit6 => l.activate(Hit::Tab(showcase::INDEX)),
            KeyF => l.activate(Hit::Wallpaper),
            KeyL => l.command(Action::ToggleLayers),
            KeyV => l.command(Action::ToggleOptics),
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
            _ => return false,
        }
        true
    }
    fn pointer(&mut self, x: f64, y: f64) -> bool {
        let pos = Vec2::new(x as f32, y as f32) / self.lab.layout.scale;
        let changed = self.lab.pointer_moved(pos);
        let icon = if self.lab.drag.is_some() {
            CursorIcon::Grabbing
        } else if self.lab.selector_at(pos).is_some() && !self.lab.help {
            CursorIcon::Grab
        } else {
            match self.lab.hit(pos) {
                Some(Hit::Lens | Hit::Switch | Hit::Menu | Hit::Seek) => CursorIcon::Grab,
                Some(_) => CursorIcon::Pointer,
                None => CursorIcon::Default,
            }
        };
        self.window.set_cursor(icon);
        changed
    }
    fn next_poll(&self) -> Option<Instant> {
        poll_deadline(
            self.last_poll,
            self.focus && self.pad.is_some(),
            self.lab.pad,
        )
    }
    fn refresh(&mut self) {
        if self.inactive() {
            return;
        }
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

// Keep foreground input latency unchanged. No pad timer is needed for an
// unfocused window, offscreen smoke test or scripted display run.
fn poll_deadline(last: Instant, listening: bool, connected: bool) -> Option<Instant> {
    listening.then(|| last + Duration::from_millis(if connected { 9 } else { 250 }))
}

fn wake_for(deadlines: [Option<Instant>; 5]) -> ControlFlow {
    deadlines
        .into_iter()
        .flatten()
        .min()
        .map_or(ControlFlow::Wait, ControlFlow::WaitUntil)
}

#[derive(Default)]
struct App {
    view: Option<View>,
    appearance: Appearance,
    composition: bool,
    smoke: bool,
    smoke_recovery: bool,
    display_test: Option<timing::DisplayTest>,
    log: Option<PathBuf>,
    failure: Option<io::Error>,
}
impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if let Some(v) = &mut self.view {
            v.resume();
            return;
        }
        let result = View::new(el, self.smoke, !self.smoke && self.display_test.is_none())
            .and_then(|mut v| {
                v.lab.appearance = self.appearance;
                if self.smoke {
                    v.lab.activate(Hit::Tab(1));
                    v.lab.update(1. / 60.);
                    if !v.repaint()? {
                        return Err(io::Error::other("Hidden frame was skipped"));
                    }
                    v.graphics.as_ref().unwrap().gpu.wait();
                    // Optionally exercise the real drop and redraw path with a known test image.
                    if let Some(path) = std::env::args_os().nth(2) {
                        v.drop_file(Path::new(&path));
                        if !v.lab.photo || !v.repaint()? {
                            return Err(io::Error::other("Photo test failed"));
                        }
                        v.graphics.as_ref().unwrap().gpu.wait();
                    }
                    if self.smoke_recovery {
                        // Restore the panel with its mixer and gamepad marker.
                        v.lab.activate(Hit::Tab(4));
                        v.lab.activate(Hit::Mixer);
                        v.lab.pad_focus = true;
                        v.lab.activate(Hit::Optics);
                        for _ in 0..120 {
                            v.lab.update(1. / 60.);
                        }
                        if !v.repaint()? || !v.lab.draw("smoke").is_layered() || !v.lab.quick.open()
                        {
                            return Err(io::Error::other("Mixer frame was skipped"));
                        }
                        v.check_recovery()?;
                        v.lab.activate(Hit::Optics);
                        if !v.repaint()? {
                            return Err(io::Error::other(
                                "Optical model switch after recovery failed",
                            ));
                        }
                        v.lab.activate(Hit::Tab(showcase::INDEX));
                        v.lab.activate(Hit::Palette(1));
                        if !v.repaint()? {
                            return Err(io::Error::other("Live composition frame was skipped"));
                        }
                        v.check_recovery()?;
                    }
                    el.exit();
                } else {
                    if self.composition {
                        v.lab.activate(Hit::Tab(showcase::INDEX));
                    }
                    if self.display_test.is_some() {
                        v.lab.activate(Hit::Fullscreen);
                        v.lab.activate(Hit::Auto);
                    }
                    if let Some(path) = self.log.take() {
                        v.trace = Some(timing::FrameLog::create(
                            &path,
                            &v.graphics.as_ref().unwrap().gpu,
                            &v.window,
                        )?);
                    }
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
    fn suspended(&mut self, el: &ActiveEventLoop) {
        if let Some(v) = &mut self.view {
            v.suspend();
            el.set_control_flow(ControlFlow::Wait);
        }
    }
    fn memory_warning(&mut self, _: &ActiveEventLoop) {
        if let Some(v) = &mut self.view {
            v.trim();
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
                let minimized = sz.width == 0 || sz.height == 0;
                let restoring = std::mem::replace(&mut v.minimized, minimized);
                if minimized {
                    v.trim();
                    return;
                }
                if (sz.width, sz.height) != v.lab.layout.size {
                    v.lab.resize((sz.width, sz.height));
                    v.stop_clock();
                } else if restoring {
                    v.stop_clock();
                } else {
                    return;
                }
            }
            WindowEvent::Occluded(hide) => {
                v.occluded = hide;
                if hide {
                    v.trim();
                } else {
                    v.stop_clock();
                }
            }
            WindowEvent::Focused(f) => {
                if f == v.focus {
                    return;
                }
                v.focus = f;
                if !f {
                    v.lab.cancel_drag();
                    v.lab.pointer_left();
                    v.lab.pad_focus = false;
                    v.lab.key_focus = false;
                }
                if let Some(pad) = v.pad.as_mut() {
                    // Disarm on blur. Drain stale events and require a neutral
                    // sample immediately upon return, before normal polling.
                    pad.poll(f);
                    v.lab.pad = pad.connected();
                    v.last_poll = Instant::now();
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(err) = v.repaint() {
                    self.failure = Some(err);
                    el.exit();
                }
                return;
            }
            WindowEvent::KeyboardInput { event, .. }
                if self.display_test.is_some() && event.physical_key == KeyCode::Escape =>
            {
                el.exit();
                return;
            }
            _ if self.display_test.is_some() => return,
            WindowEvent::CursorMoved { position, .. } => {
                if !v.pointer(position.x, position.y) {
                    return;
                }
            }
            WindowEvent::CursorLeft { .. } => {
                if !v.lab.pointer_left() {
                    return;
                }
            }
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
                    TouchPhase::Ended => {
                        v.lab.release();
                        v.lab.pointer_left();
                    }
                    TouchPhase::Cancelled => {
                        v.lab.cancel_drag();
                        v.lab.pointer_left();
                    }
                    _ => {}
                }
            }
            WindowEvent::DroppedFile(path) => v.drop_file(&path),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                if code == KeyCode::Tab
                    && event.repeat
                    && let Some(log) = &mut v.trace
                {
                    log.tab_repeat();
                }
                if !View::keyboard(&mut v.lab, code, event.repeat) {
                    return;
                }
            }
            _ => return,
        }
        v.refresh();
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let Some(v) = &mut self.view else { return };
        let inactive = v.inactive();
        if let Some(log) = &mut v.trace {
            match log.sample(&mut v.lab, v.focus, inactive) {
                Ok(true) if let Some(test) = &mut self.display_test => {
                    if test.step(&mut v.lab) {
                        v.refresh();
                    }
                    if test.complete() {
                        el.exit();
                        return;
                    }
                }
                Err(e) if self.display_test.is_some() => {
                    self.failure = Some(e);
                    el.exit();
                    return;
                }
                Err(_) => {
                    v.trace = None;
                    v.lab.message("Не удалось записать журнал кадров");
                    v.refresh();
                }
                _ => {}
            }
        }
        if inactive {
            el.set_control_flow(if self.display_test.is_some() {
                ControlFlow::WaitUntil(Instant::now() + Duration::from_secs(1))
            } else {
                ControlFlow::Wait
            });
            return;
        }
        let now = Instant::now();
        if v.release_overlay_at.is_some_and(|at| now >= at) {
            if let Some(g) = &mut v.graphics {
                g.studio.release_overlay();
            }
            v.release_overlay_at = None;
        }
        if v.retry.deadline.is_some_and(|at| now >= at)
            || v.graphics.as_ref().is_some_and(|g| g.check().is_err())
        {
            v.retry.deadline = None;
            v.refresh();
        }
        if v.next_poll().is_some_and(|at| now >= at)
            && let Some(p) = v.pad.as_mut()
        {
            let keys = p.poll(true);
            let mut changed = v.lab.pad != p.connected();
            v.lab.pad = p.connected();
            if !v.lab.pad {
                v.lab.pad_focus = false;
            }
            v.last_poll = now;
            for action in keys {
                changed |= v.lab.pad_command(action);
            }
            if changed {
                v.refresh();
            }
        }
        if v.lab.message_time > 0. {
            if let Some(last) = v.toast_clock.replace(now) {
                v.lab.message_time -= (now - last).as_secs_f32();
            }
            if v.lab.message_time <= 0. {
                v.toast_clock = None;
                v.refresh();
            }
        }
        // Timers are independent of input. A window with no work can sleep
        // until an OS event without missing a retry, overlay trim or log row.
        el.set_control_flow(wake_for([
            v.next_poll(),
            v.retry.deadline,
            v.release_overlay_at,
            v.toast_clock
                .map(|_| now + Duration::from_secs_f32(v.lab.message_time)),
            v.trace.as_ref().map(|_| now + Duration::from_secs(1)),
        ]));
    }
}
fn appearance_flag(appearance: &mut Appearance, flag: &std::ffi::OsStr) -> bool {
    if flag == "--increase-contrast" {
        appearance.increase_contrast = true;
    } else if flag == "--reduce-transparency" {
        appearance.reduce_transparency = true;
    } else {
        return false;
    }
    true
}

fn run() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let mut appearance = Appearance::default();
    let mut flag = args.next().unwrap_or_default();
    while appearance_flag(&mut appearance, &flag) {
        flag = args.next().unwrap_or_default();
    }
    let mode = flag.to_str().unwrap_or("");
    if mode == "--settings-preview" {
        let out = args
            .next()
            .ok_or_else(|| io::Error::other("Expected output folder"))?;
        let mut half = false;
        let mut scale = glass_lab::view::BackdropScale::Half;
        for flag in args {
            if flag == "--quarter-backdrop" {
                scale = glass_lab::view::BackdropScale::Quarter;
            } else if flag == "--half-color" {
                half = true;
            } else if !appearance_flag(&mut appearance, &flag) {
                return Err(io::Error::other(format!(
                    "Unexpected {mode} option {flag:?}"
                )));
            }
        }
        return report::settings(Path::new(&out), appearance, scale, half);
    }
    if appearance != Appearance::default() && !matches!(mode, "" | "--composition" | "--preview") {
        return Err(io::Error::other(
            "Appearance options require interactive mode or --preview",
        ));
    }
    if matches!(
        mode,
        "--preview" | "--sequence" | "--bench" | "--stress" | "--ui-review"
    ) {
        let path = args
            .next()
            .ok_or_else(|| io::Error::other("Expected output folder"))?;
        use glass_lab::view::OpticalModel;
        let mut model = OpticalModel::default();
        for flag in args {
            if flag == "--classic" && model == OpticalModel::Projected {
                model = OpticalModel::Classic;
            } else if flag == "--enhanced" && model == OpticalModel::Projected {
                model = OpticalModel::Enhanced;
            } else if mode != "--preview" || !appearance_flag(&mut appearance, &flag) {
                return Err(io::Error::other(format!(
                    "Unexpected {mode} option {flag:?}"
                )));
            }
        }
        return report::run(mode, Path::new(&path), model, appearance);
    }
    if mode == "--composition" {
        for flag in args.by_ref() {
            if !appearance_flag(&mut appearance, &flag) {
                return Err(io::Error::other(format!(
                    "Unexpected {mode} option {flag:?}"
                )));
            }
        }
    }
    let display = mode == "--display-test";
    let log = if mode == "--frame-log" || display {
        Some(PathBuf::from(
            args.next()
                .ok_or_else(|| io::Error::other("Expected CSV path"))?,
        ))
    } else {
        None
    };
    if mode.starts_with("--")
        && !matches!(mode, "--smoke" | "--smoke-recovery" | "--composition")
        && log.is_none()
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "Unknown option {mode}. Expected --composition, --preview, --sequence, --bench, --stress, --ui-review, --frame-log, --display-test, --smoke or --smoke-recovery"
            ),
        ));
    }
    let mut app = App {
        appearance,
        composition: mode == "--composition",
        smoke: matches!(mode, "--smoke" | "--smoke-recovery"),
        smoke_recovery: mode == "--smoke-recovery",
        display_test: display.then(timing::DisplayTest::default),
        log,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presentation_changes_keep_pointer_capture_and_input_modality() {
        let mut lab = Lab::new((1600, 900));
        lab.draw("DX12");
        let rect = lab
            .targets
            .iter()
            .find(|(_, hit)| *hit == Hit::Lens)
            .unwrap()
            .0;
        lab.pointer_moved(rect.center());
        lab.press();
        let grab = lab.drag.expect("lens captured");
        let before = lab.profile;
        for key in [KeyCode::KeyC, KeyCode::KeyT] {
            assert!(View::keyboard(&mut lab, key, false));
            assert!(!View::keyboard(&mut lab, key, true));
            let frame = lab.draw("DX12");
            assert!(frame.appearance().increase_contrast);
            assert_eq!(frame.appearance().reduce_transparency, key == KeyCode::KeyT);
            assert_eq!(lab.drag, Some(grab));
            assert_eq!(lab.profile, before);
        }
        lab.release();
        lab.pad_focus = true;
        lab.help = true;
        assert!(View::keyboard(&mut lab, KeyCode::KeyT, false));
        assert!(lab.pad_focus && lab.help);
        assert!(!lab.appearance.reduce_transparency);
    }

    #[test]
    fn background_sleeps_but_other_deadlines_still_fire() {
        let now = Instant::now();
        let after = |ms| now + Duration::from_millis(ms);
        for connected in [false, true] {
            let poll = poll_deadline(now, false, connected);
            assert_eq!(wake_for([poll, None, None, None, None]), ControlFlow::Wait);
            assert_eq!(
                wake_for([
                    poll,
                    None,
                    Some(after(3000)),
                    Some(after(400)),
                    Some(after(1000))
                ]),
                ControlFlow::WaitUntil(after(400))
            );
        }
        assert_eq!(poll_deadline(now, true, true), Some(after(9)));
        assert_eq!(poll_deadline(now, true, false), Some(after(250)));
        assert_eq!(
            wake_for([Some(after(9)), Some(after(5)), None, None, None]),
            ControlFlow::WaitUntil(after(5))
        );
    }

    #[test]
    fn settled_stick_and_frozen_pointer_do_not_wake_the_renderer() {
        let mut lab = Lab::new((1600, 900));
        for scene in 0..model::SCENES {
            lab.activate(Hit::Tab(scene));
            let right = Action::Move(1., 0.);
            for _ in 0..240 {
                lab.pad_command(right);
                lab.update(1. / 120.);
            }
            assert!(!lab.update(1. / 120.), "scene {scene}");
            assert!(!lab.pad_command(right), "scene {scene}");
            assert!(lab.pad_command(Action::Move(-1., 0.)), "scene {scene}");
            assert!(lab.update(1. / 120.), "scene {scene}");
        }
        lab.command(Action::Freeze);
        let p = Vec2::new(171., 295.);
        assert!(!lab.pointer_moved(p));
        assert_eq!(lab.cursor, p);
        assert!(!lab.pad_command(Action::Move(-1., 0.)));
        assert!(lab.pad_command(Action::Freeze));
        assert!(lab.pointer_moved(p));
        assert!(!lab.pointer_moved(p));
    }
}

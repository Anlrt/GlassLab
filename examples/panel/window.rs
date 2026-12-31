//! A demand-driven desktop host. Pointer coordinates stay in physical pixels.
#[path = "../../support/gamepad.rs"]
mod gamepad;
#[path = "replay.rs"]
mod replay;

use super::Panel;
use gamepad::{Action, Pad};
use glass_lab::{
    optics::Vec2,
    view::{self, Gpu, OpticalModel, Size, Studio},
    wgpu::{CurrentSurfaceTexture, Surface, SurfaceConfiguration},
};
use replay::Replay;
use std::{
    io,
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{MouseButton, MouseScrollDelta, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{CursorIcon, Fullscreen, Window, WindowId},
};

#[derive(PartialEq, Eq)]
enum Contact {
    Mouse,
    Finger(u64),
}

// Pad already handles the D-pad repeat. Give a held stick the same cadence,
// with a lower release threshold to avoid retriggering near the dead zone.
#[derive(Default)]
struct Stick(Option<(KeyCode, Instant)>);

impl Stick {
    fn sample(&mut self, now: Instant, v: Vec2) -> Option<KeyCode> {
        let threshold = if self.0.is_some() { 0.26 } else { 0.46 };
        if v.abs().max_element() < threshold {
            self.0 = None;
            return None;
        }
        let key = if v.x.abs() > v.y.abs() {
            if v.x < 0. {
                KeyCode::ArrowLeft
            } else {
                KeyCode::ArrowRight
            }
        } else if v.y < 0. {
            KeyCode::ArrowUp
        } else {
            KeyCode::ArrowDown
        };
        let delay = match self.0 {
            Some((dir, next)) if dir == key && now < next => return None,
            Some((dir, _)) if dir == key => 90,
            _ => 365,
        };
        self.0 = Some((key, now + Duration::from_millis(delay)));
        Some(key)
    }
}

// Below zero, the shade, title, toggle fill and staggered tiles all clamp to
// their closed state. The two header buttons can still animate independently.
fn clipped(panel: &Panel) -> bool {
    let s = &panel.state;
    let still = |a: &super::Animated| a.value == a.target && a.velocity == 0.;
    s.open.target == 0.
        && s.open.value <= 0.
        && s.caption_time == 0.
        && s.hint_time == 0.
        && still(&s.caption)
        && still(&s.clarity)
        && still(&s.tint)
        && still(&s.emphasis[super::Action::Wall as usize])
        && still(&s.emphasis[super::Action::Toggle as usize])
        && s.position.as_ref().is_none_or(|xy| xy.iter().all(still))
        && s.hover.is_none()
        && s.focus.is_none()
        && s.held.is_none()
        && s.anchor.is_none()
}

const CLIPPED_TICK: Duration = Duration::from_millis(8);

#[test]
fn clipping_preserves_rebound_and_wakes_on_reversal_or_header_changes() {
    let mut panel = Panel::default();
    panel.state.open.snap(1.);
    panel.key(KeyCode::Tab, false);
    let mut hidden = 0;
    let mut rebounded = false;
    for _ in 0..180 {
        if !panel.step(CLIPPED_TICK.as_secs_f32()) {
            break;
        }
        if clipped(&panel) {
            hidden += 1;
        } else if hidden > 0 && panel.state.open.value > 0. {
            rebounded = true;
        }
    }
    assert!(hidden > 10 && rebounded);
    assert_eq!(panel.state.open.value, 0.);
    assert!(clipped(&panel));
    panel.key(KeyCode::Tab, false);
    assert!(!clipped(&panel));
    panel.key(KeyCode::Tab, false);
    assert!(clipped(&panel));
    panel.key(KeyCode::KeyW, false);
    assert!(!clipped(&panel));
}

struct View {
    window: Arc<Window>,
    surface: Surface<'static>,
    config: SurfaceConfiguration,
    gpu: Gpu,
    studio: Studio,
    size: Size,
    focused: bool,
    occluded: bool,
    contact: Option<Contact>,
    cursor: Option<Vec2>,
    over: bool,
    pad: Pad,
    stick: Stick,
    poll_at: Option<Instant>,
    clock: Option<Instant>,
    clipped_at: Option<Instant>,
    last_overlay: Option<Instant>,
    retry: Option<Instant>,
}

impl View {
    fn new(el: &ActiveEventLoop, panel: &mut Panel, replay: bool) -> io::Result<Self> {
        let monitor = el.primary_monitor();
        let unit = monitor
            .as_ref()
            .map_or(80, |m| {
                let size = m.size();
                ((size.width as f64 / 16.).min(size.height as f64 / 9.) * 0.84).round() as u32
            })
            .max(1);
        let attrs = Window::default_attributes()
            .with_title("Glass Lab · Control Panel")
            .with_active(!replay)
            .with_inner_size(PhysicalSize::new(unit * 16, unit * 9))
            .with_min_inner_size(PhysicalSize::new(unit.min(40) * 16, unit.min(40) * 9))
            .with_visible(false);
        let window = Arc::new(el.create_window(attrs).map_err(io::Error::other)?);
        if let Some(m) = monitor {
            let origin = m.position();
            let outer = window.outer_size();
            window.set_outer_position(PhysicalPosition::new(
                origin.x + (m.size().width.saturating_sub(outer.width) / 2) as i32,
                origin.y + (m.size().height.saturating_sub(outer.height) / 2) as i32,
            ));
        }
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
        // DX12 advertises Mailbox first. Pace redraws by presentation
        // without serializing CPU and GPU work on slower adapters.
        config.present_mode = glass_lab::wgpu::PresentMode::Fifo;
        surface.configure(&gpu.device, &config);
        let mut studio = Studio::new(&gpu.device, config.format);
        studio.set_optical_model(OpticalModel::Projected);
        panel.resize((config.width, config.height));
        window.set_visible(true);
        window.request_redraw();
        Ok(Self {
            focused: window.has_focus(),
            window,
            surface,
            config,
            gpu,
            studio,
            size: (size.width, size.height),
            occluded: false,
            contact: None,
            cursor: None,
            over: false,
            pad: Pad::new(),
            stick: Stick::default(),
            poll_at: None,
            clock: None,
            clipped_at: None,
            last_overlay: None,
            retry: None,
        })
    }

    fn visible(&self) -> bool {
        !self.occluded && self.size.0 > 0 && self.size.1 > 0
    }

    fn point(&mut self, panel: &mut Panel, cursor: Option<Vec2>) -> bool {
        self.cursor = cursor;
        let before = (panel.state.hover, panel.state.focus);
        let over = panel.pointer(cursor);
        if over != self.over {
            self.over = over;
            self.window.set_cursor(if over {
                CursorIcon::Pointer
            } else {
                CursorIcon::Default
            });
        }
        self.contact.is_some() || before != (panel.state.hover, panel.state.focus)
    }

    fn cancel(&mut self, panel: &mut Panel) {
        if self.poll_at.take().is_some() {
            self.pad.poll(false);
            self.stick = Stick::default();
        }
        self.clock = None;
        self.clipped_at = None;
        self.retry = None;
        self.contact = None;
        panel.cancel();
        self.point(panel, None);
    }

    fn poll(&mut self, panel: &mut Panel, now: Instant) -> bool {
        let mut motion = Vec2::ZERO;
        let mut changed = false;
        for action in self.pad.poll(true) {
            let key = match action {
                Action::Up => KeyCode::ArrowUp,
                Action::Down => KeyCode::ArrowDown,
                Action::Left => KeyCode::ArrowLeft,
                Action::Right => KeyCode::ArrowRight,
                Action::South => KeyCode::Enter,
                Action::East => KeyCode::Escape,
                Action::West => KeyCode::KeyW,
                Action::North => KeyCode::KeyM,
                Action::LeftShoulder => KeyCode::PageUp,
                Action::RightShoulder => KeyCode::PageDown,
                Action::Menu => KeyCode::Tab,
                Action::Move(x, y) => {
                    motion = Vec2::new(x, y);
                    continue;
                }
                _ => continue,
            };
            if panel.key(key, false) {
                return true;
            }
            changed = true;
        }
        if let Some(key) = self.stick.sample(now, motion)
            && !changed
        {
            if panel.key(key, false) {
                return true;
            }
            changed = true;
        }
        if changed {
            self.window.request_redraw();
        }
        let delay = if self.pad.connected() { 9 } else { 250 };
        self.poll_at = Some(now + Duration::from_millis(delay));
        false
    }

    // Keep the exact spring and its velocity for reversals. Probe a copy so
    // the first positive rebound still advances at the normal frame boundary.
    fn tick_clipped(&mut self, panel: &mut Panel, now: Instant) {
        self.clipped_at = None;
        let Some(last) = self.clock else { return };
        let dt = (now - last).as_secs_f32().min(0.05);
        let mut open = panel.state.open;
        open.step(dt);
        if !clipped(panel) || open.value > 0. {
            self.window.request_redraw();
        } else {
            self.clock = panel.step(dt).then_some(now);
            self.clipped_at = self.clock.map(|t| t + CLIPPED_TICK);
        }
    }

    fn draw(&mut self, panel: &mut Panel, replay: Option<&mut Replay>) -> io::Result<()> {
        // Never skip an OS redraw (resize, exposure, focus or fresh input).
        self.clipped_at = None;
        self.retry = None;
        if !self.visible() {
            return Ok(());
        }
        if self.size != (self.config.width, self.config.height) {
            (self.config.width, self.config.height) = self.size;
            self.surface.configure(&self.gpu.device, &self.config);
        }
        panel.prepare(&mut self.studio);
        let begin = replay.as_ref().map(|_| Instant::now());
        let frame = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(f) | CurrentSurfaceTexture::Suboptimal(f) => f,
            CurrentSurfaceTexture::Validation => {
                return Err(io::Error::other("Invalid display surface"));
            }
            status => {
                if matches!(
                    status,
                    CurrentSurfaceTexture::Outdated | CurrentSurfaceTexture::Lost
                ) {
                    self.surface.configure(&self.gpu.device, &self.config);
                }
                let delay = if matches!(status, CurrentSurfaceTexture::Occluded) {
                    250
                } else {
                    16
                };
                self.retry = Some(Instant::now() + Duration::from_millis(delay));
                self.clock = None;
                return Ok(());
            }
        };
        let now = Instant::now();
        let dt = self
            .clock
            .map_or(1. / 120., |t| (now - t).as_secs_f32().min(0.05));
        let moving = (self.focused || replay.is_some()) && panel.step(dt);
        self.clock = moving.then_some(now);
        self.studio.draw(
            &self.gpu,
            &frame.texture.create_view(&Default::default()),
            panel.frame(self.size),
        );
        let submitted = replay.as_ref().map(|_| Instant::now());
        self.window.pre_present_notify();
        self.gpu.queue.present(frame);
        if panel.state.open.value > 0. {
            self.last_overlay = Some(now);
        }
        if let (Some(log), Some(begin), Some(submitted)) = (replay, begin, submitted) {
            log.record(self, begin, now, submitted)?;
        }
        if moving && clipped(panel) {
            self.clipped_at = Some(now + CLIPPED_TICK);
        } else if moving {
            self.window.request_redraw();
        }
        Ok(())
    }
}

struct App {
    panel: Panel,
    replay: Option<Replay>,
    view: Option<View>,
    error: Option<io::Error>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.view.is_none() {
            match View::new(el, &mut self.panel, self.replay.is_some()) {
                Ok(view) => {
                    if let Some(log) = self.replay.as_mut() {
                        log.start = Instant::now();
                        self.panel.state.show(true);
                    }
                    self.view = Some(view);
                }
                Err(e) => {
                    self.error = Some(e);
                    el.exit();
                }
            }
        }
    }

    fn suspended(&mut self, el: &ActiveEventLoop) {
        if let Some(mut view) = self.view.take() {
            view.cancel(&mut self.panel);
        }
        el.set_control_flow(ControlFlow::Wait);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(v) = &mut self.view else { return };
        if v.window.id() != id {
            return;
        }
        let panel = &mut self.panel;
        match event {
            WindowEvent::CloseRequested => return el.exit(),
            WindowEvent::RedrawRequested => {
                if let Err(e) = v.draw(panel, self.replay.as_mut()) {
                    self.error = Some(e);
                    el.exit();
                }
                return;
            }
            WindowEvent::Resized(size) => {
                v.size = (size.width, size.height);
                if size.width == 0 || size.height == 0 {
                    v.cancel(panel);
                    v.studio.release_targets();
                    v.last_overlay = None;
                    return;
                }
                if v.contact.is_some() {
                    v.cancel(panel);
                }
                panel.resize(v.size);
                v.point(panel, v.cursor);
            }
            WindowEvent::Occluded(covered) => {
                v.occluded = covered;
                if covered {
                    v.cancel(panel);
                }
            }
            _ if self.replay.is_some() => return,
            WindowEvent::Focused(focused) => {
                v.focused = focused;
                if !focused {
                    v.cancel(panel);
                }
            }
            WindowEvent::DroppedFile(path) => panel.drop_wallpaper(path, &mut v.studio),
            _ if !v.visible() => return,
            WindowEvent::CursorMoved { position, .. } => {
                let p = Vec2::new(position.x as f32, position.y as f32);
                if v.cursor == Some(p) || matches!(v.contact, Some(Contact::Finger(_))) {
                    return;
                }
                if !v.focused {
                    v.cursor = Some(p);
                    return;
                }
                if !v.point(panel, Some(p)) {
                    return;
                }
            }
            // winit captures a pressed mouse. Preserve the drag and accept
            // out-of-bounds coordinates until button up or focus loss.
            WindowEvent::CursorLeft { .. } if v.contact.is_none() => {
                if !v.point(panel, None) {
                    return;
                }
            }
            _ if !v.focused => return,
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                if state.is_pressed() && v.contact.is_none() {
                    let Some(p) = v.cursor else { return };
                    v.contact = Some(Contact::Mouse);
                    panel.press(p);
                } else if !state.is_pressed() && v.contact == Some(Contact::Mouse) {
                    v.contact = None;
                    panel.release();
                } else {
                    return;
                }
            }
            WindowEvent::Touch(t) => {
                let p = Vec2::new(t.location.x as f32, t.location.y as f32);
                match t.phase {
                    TouchPhase::Started if v.contact.is_none() => {
                        v.contact = Some(Contact::Finger(t.id));
                        panel.pointer(Some(p));
                        panel.press(p);
                    }
                    _ if v.contact != Some(Contact::Finger(t.id)) => return,
                    TouchPhase::Moved => {
                        panel.pointer(Some(p));
                    }
                    TouchPhase::Ended => {
                        panel.pointer(Some(p));
                        panel.release();
                        v.contact = None;
                        v.point(panel, None);
                    }
                    TouchPhase::Cancelled => v.cancel(panel),
                    _ => return,
                }
            }
            WindowEvent::MouseWheel { delta, .. } if v.contact.is_none() => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => {
                        (p.y / (40. * v.window.scale_factor())) as f32
                    }
                };
                if !lines.is_finite() || lines == 0. {
                    return;
                }
                panel.wheel(lines);
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state.is_pressed() => {
                let PhysicalKey::Code(key) = event.physical_key else {
                    return;
                };
                // Ignored key repeats must not schedule extra presents.
                if event.repeat
                    && !matches!(
                        key,
                        KeyCode::ArrowUp
                            | KeyCode::ArrowDown
                            | KeyCode::ArrowLeft
                            | KeyCode::ArrowRight
                    )
                {
                    return;
                }
                if key == KeyCode::F11 {
                    let full = v.window.fullscreen().is_none();
                    v.window
                        .set_fullscreen(full.then_some(Fullscreen::Borderless(None)));
                    return;
                }
                if panel.key(key, event.repeat) {
                    return el.exit();
                }
            }
            _ => return,
        }
        if v.visible() {
            v.window.request_redraw();
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let Some(v) = &mut self.view else { return };
        let now = Instant::now();
        let mut next = None;
        if let Some(log) = self.replay.as_mut() {
            next = log.tick(now, &mut self.panel, v);
            if next.is_none() {
                return el.exit();
            }
        } else if cfg!(windows)
            && v.focused
            && v.visible()
            && v.poll_at.is_none_or(|t| t <= now)
            && v.poll(&mut self.panel, now)
        {
            return el.exit();
        }
        if v.retry.is_some_and(|t| t <= now) {
            v.retry = None;
            v.window.request_redraw();
        }
        if v.clipped_at.is_some_and(|t| t <= now) {
            v.tick_clipped(&mut self.panel, now);
        }
        // Keep the full-size intermediate image through short reversals and
        // rebounds. Retire it once, without requesting another presentation.
        let open = &self.panel.state.open;
        if open.target == 0.
            && open.value <= 0.
            && let Some(last) = v.last_overlay
        {
            let deadline = last + Duration::from_secs(1);
            if now >= deadline {
                v.studio.release_overlay();
                v.last_overlay = None;
            } else {
                next = Some(next.map_or(deadline, |t| t.min(deadline)));
            }
        }
        let next = v
            .poll_at
            .into_iter()
            .chain(v.retry)
            .chain(v.clipped_at)
            .chain(next)
            .min();
        el.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

pub(super) fn run(panel: Panel) -> io::Result<()> {
    launch(panel, None)
}

pub(super) fn run_replay(panel: Panel, path: std::path::PathBuf) -> io::Result<()> {
    launch(panel, Some(Replay::new(path)?))
}

fn launch(panel: Panel, replay: Option<Replay>) -> io::Result<()> {
    let events = EventLoop::new().map_err(io::Error::other)?;
    let mut app = App {
        panel,
        replay,
        view: None,
        error: None,
    };
    events.run_app(&mut app).map_err(io::Error::other)?;
    if let Some(log) = app.replay.as_mut() {
        log.flush()?;
    }
    app.error.map_or(Ok(()), Err)
}

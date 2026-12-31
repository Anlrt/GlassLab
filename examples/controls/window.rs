//! Optional desktop adapter. The controls have no dependency on winit.
#[path = "../../support/gamepad.rs"]
mod gamepad;

use super::{Event, Gpu, Settings, Source, Studio, Vec2, layout, view};
use gamepad::{Action, Pad};
use glass_lab::wgpu::{CurrentSurfaceTexture, Surface, SurfaceConfiguration};
use std::{
    io,
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};

fn keyboard(code: KeyCode, repeat: bool) -> Option<Action> {
    Some(match code {
        KeyCode::ArrowDown | KeyCode::Tab => Action::Down,
        KeyCode::ArrowUp => Action::Up,
        KeyCode::ArrowLeft => Action::Left,
        KeyCode::ArrowRight => Action::Right,
        KeyCode::Enter | KeyCode::Space if !repeat => Action::South,
        KeyCode::Escape if !repeat => Action::East,
        _ => return None,
    })
}

// Both sources enter through one route. Only directional actions repeat.
fn dispatch(settings: &mut Settings, source: Source, action: Action) -> bool {
    let event = match action {
        Action::Down | Action::Up => {
            settings.navigate(if action == Action::Down { 1 } else { -1 }, source);
            return true;
        }
        Action::Left => Event::Step(-1),
        Action::Right => Event::Step(1),
        Action::South => Event::Activate,
        Action::East => Event::Cancel,
        _ => return false,
    };
    settings.form.ui.action(event, source, false);
    if event == Event::Cancel {
        settings.form.ui.focus(None);
    }
    settings.apply_changes();
    true
}

fn deadline(now: Instant, connected: bool) -> Instant {
    now + Duration::from_millis(if connected { 9 } else { 250 })
}

struct View {
    window: Arc<Window>,
    surface: Surface<'static>,
    config: SurfaceConfiguration,
    gpu: Gpu,
    studio: Studio,
    cursor: Option<Vec2>,
    clock: Option<Instant>,
    pad: Pad,
    next_poll: Option<Instant>,
    focused: bool,
    occluded: bool,
}

impl View {
    fn new(el: &ActiveEventLoop, settings: &mut Settings) -> io::Result<Self> {
        let attr = Window::default_attributes()
            .with_title("Glass Lab • Controls")
            .with_visible(!cfg!(test))
            .with_inner_size(LogicalSize::new(960., 640.))
            .with_min_inner_size(LogicalSize::new(480., 360.));
        let window = Arc::new(el.create_window(attr).map_err(io::Error::other)?);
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
        config.present_mode = glass_lab::wgpu::PresentMode::Fifo;
        surface.configure(&gpu.device, &config);
        let studio = Studio::new(&gpu.device, config.format);
        let mut view = Self {
            focused: window.has_focus(),
            occluded: false,
            pad: Pad::new(),
            next_poll: None,
            window,
            surface,
            config,
            gpu,
            studio,
            cursor: None,
            clock: None,
        };
        view.sync_focus(settings);
        Ok(view)
    }

    fn sync_focus(&mut self, settings: &mut Settings) {
        if !self.focused || self.occluded {
            self.cursor = None;
            settings.input(Event::Focus(false));
        }
        let active = cfg!(windows) && self.focused && !self.occluded;
        if active == self.next_poll.is_some() {
            return;
        }
        // Disarm on blur. Discard queued taps and require a neutral sample
        // when focus returns, even if a button has been held throughout.
        self.pad.poll(active);
        self.next_poll = active.then(|| deadline(Instant::now(), self.pad.connected()));
    }

    fn redraw(&mut self, settings: &mut Settings) -> io::Result<()> {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            self.clock = None;
            return Ok(());
        }
        if (self.config.width, self.config.height) != (size.width, size.height) {
            (self.config.width, self.config.height) = (size.width, size.height);
            self.surface.configure(&self.gpu.device, &self.config);
        }
        let frame = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(f) | CurrentSurfaceTexture::Suboptimal(f) => f,
            CurrentSurfaceTexture::Outdated | CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.gpu.device, &self.config);
                self.window.request_redraw();
                return Ok(());
            }
            CurrentSurfaceTexture::Timeout => {
                self.window.request_redraw();
                return Ok(());
            }
            CurrentSurfaceTexture::Occluded => {
                self.clock = None;
                return Ok(());
            }
            CurrentSurfaceTexture::Validation => {
                return Err(io::Error::other("Surface validation failed"));
            }
        };
        let now = Instant::now();
        let dt = self.clock.map_or(0., |last| (now - last).as_secs_f32());
        let moving = settings.form.ui.step(dt);
        self.clock = moving.then_some(now);
        let drawing = settings.draw((size.width, size.height));
        self.studio.draw(
            &self.gpu,
            &frame.texture.create_view(&Default::default()),
            drawing,
        );
        self.gpu.queue.present(frame);
        if moving {
            self.window.request_redraw();
        }
        Ok(())
    }
}

struct App {
    settings: Settings,
    view: Option<View>,
    error: Option<io::Error>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.view.is_none() {
            match View::new(el, &mut self.settings) {
                Ok(view) => {
                    view.window.request_redraw();
                    self.view = Some(view);
                }
                Err(e) => {
                    self.error = Some(e);
                    el.exit();
                }
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(view) = &mut self.view else { return };
        let settings = &mut self.settings;
        match event {
            WindowEvent::CloseRequested => {
                el.exit();
                return;
            }
            WindowEvent::Focused(f) => {
                view.focused = f;
                view.sync_focus(settings);
            }
            WindowEvent::Occluded(o) => {
                view.occluded = o;
                view.sync_focus(settings);
            }
            WindowEvent::Resized(_) | WindowEvent::CursorLeft { .. } => {
                view.cursor = None;
                settings.input(Event::Cancel);
            }
            WindowEvent::CursorMoved { position, .. } if view.focused && !view.occluded => {
                let size = view.window.inner_size();
                if size.width == 0 || size.height == 0 {
                    return;
                }
                let (scale, panel) = layout((size.width, size.height));
                let p = Vec2::new(position.x as f32, position.y as f32) / scale
                    - Vec2::new(panel.x, panel.y);
                view.cursor = Some(p);
                settings.input(Event::Move(p));
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } if view.focused && !view.occluded => {
                let Some(p) = view.cursor else { return };
                settings.input(if state == ElementState::Pressed {
                    Event::Press(p)
                } else {
                    Event::Release(p)
                });
            }
            WindowEvent::KeyboardInput { event, .. }
                if view.focused && !view.occluded && event.state == ElementState::Pressed =>
            {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                let Some(action) = keyboard(code, event.repeat) else {
                    return;
                };
                dispatch(settings, Source::Keyboard, action);
            }
            WindowEvent::RedrawRequested => {
                if let Err(e) = view.redraw(settings) {
                    self.error = Some(e);
                    el.exit();
                }
                return;
            }
            _ => return,
        }
        view.window.request_redraw();
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let Some(view) = &mut self.view else { return };
        let Some(mut next) = view.next_poll else {
            el.set_control_flow(ControlFlow::Wait);
            return;
        };
        let now = Instant::now();
        if now >= next {
            let mut changed = false;
            let connected = view.pad.connected();
            for action in view.pad.poll(true) {
                changed |= dispatch(&mut self.settings, Source::Controller, action);
            }
            if connected && !view.pad.connected() {
                changed |= self.settings.form.ui.source() == Some(Source::Controller);
                self.settings.form.ui.disconnect(Source::Controller);
                self.settings.apply_changes();
            }
            if changed {
                view.window.request_redraw();
            }
            next = deadline(now, view.pad.connected());
            view.next_poll = Some(next);
        }
        el.set_control_flow(ControlFlow::WaitUntil(next));
    }
}

pub(super) fn run(settings: Settings) -> io::Result<()> {
    let el = EventLoop::new().map_err(io::Error::other)?;
    let mut app = App {
        settings,
        view: None,
        error: None,
    };
    el.run_app(&mut app).map_err(io::Error::other)?;
    app.error.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::super::{Depth, GlassSlider};
    use super::*;

    #[cfg(windows)]
    #[test]
    #[ignore = "requires a Windows desktop and graphics adapter"]
    fn hidden_window_presents_a_frame_with_live_input() {
        use winit::platform::windows::EventLoopBuilderExtWindows;
        struct Smoke(bool);
        impl ApplicationHandler for Smoke {
            fn resumed(&mut self, el: &ActiveEventLoop) {
                let mut settings = Settings::default();
                let mut view = View::new(el, &mut settings).unwrap();
                dispatch(&mut settings, Source::Keyboard, Action::Down);
                dispatch(&mut settings, Source::Controller, Action::Right);
                assert_eq!(settings.prefs.background, 1);
                view.redraw(&mut settings).unwrap();
                view.gpu.wait();
                self.0 = view.clock.is_some();
                el.exit();
            }
            fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
        }
        let mut smoke = Smoke(false);
        EventLoop::builder()
            .with_any_thread(true)
            .build()
            .unwrap()
            .run_app(&mut smoke)
            .unwrap();
        assert!(smoke.0, "no active frame presented");
    }

    #[test]
    fn keyboard_and_controller_share_navigation_and_activation() {
        let mut settings = Settings::default();
        for (code, action) in [
            (KeyCode::ArrowDown, Action::Down),
            (KeyCode::ArrowUp, Action::Up),
            (KeyCode::ArrowLeft, Action::Left),
            (KeyCode::ArrowRight, Action::Right),
            (KeyCode::Space, Action::South),
            (KeyCode::Enter, Action::South),
            (KeyCode::Escape, Action::East),
        ] {
            assert_eq!(keyboard(code, false), Some(action));
        }
        assert_eq!(keyboard(KeyCode::Space, true), None);
        assert_eq!(keyboard(KeyCode::Enter, true), None);
        assert_eq!(keyboard(KeyCode::ArrowRight, true), Some(Action::Right));
        dispatch(&mut settings, Source::Keyboard, Action::Down);
        dispatch(&mut settings, Source::Controller, Action::Right);
        assert_eq!(settings.prefs.background, 1);
        assert_eq!(settings.form.ui.source(), Some(Source::Controller));
        dispatch(&mut settings, Source::Keyboard, Action::Left);
        assert_eq!(settings.prefs.background, 0);
        for _ in 0..3 {
            dispatch(&mut settings, Source::Controller, Action::Down);
        }
        dispatch(&mut settings, Source::Controller, Action::South);
        assert!(settings.prefs.reduce);
        assert!(!dispatch(
            &mut settings,
            Source::Controller,
            Action::Move(0.1, 0.1)
        ));
        dispatch(&mut settings, Source::Controller, Action::East);
        assert!(settings.form.ui.focused().is_none());
    }

    #[test]
    fn back_cancels_an_active_pointer_drag() {
        let mut settings = Settings::default();
        let p = settings.form.ui.bounds(Depth.key()).unwrap().center();
        settings.input(Event::Press(p));
        settings.input(Event::Move(p + Vec2::X * 300.));
        assert_eq!(
            settings
                .form
                .ui
                .get::<GlassSlider>(Depth.key())
                .unwrap()
                .preview(),
            80.
        );
        dispatch(&mut settings, Source::Controller, Action::East);
        assert_eq!(
            settings
                .form
                .ui
                .get::<GlassSlider>(Depth.key())
                .unwrap()
                .preview(),
            47.
        );
        assert!(
            !settings
                .form
                .ui
                .get::<GlassSlider>(Depth.key())
                .unwrap()
                .pressed()
        );
        assert!(settings.form.ui.focused().is_none());
    }
}

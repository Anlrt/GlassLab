//! Windows and desktop event handling stays outside the library and the home model.
#[path = "../../support/gamepad.rs"]
mod gamepad;

use super::{Home, Input, host::Host};
use gamepad::{Action, Pad};
use glass_lab::{
    optics::Vec2,
    view::{self, Gpu, Size, Studio},
    wgpu::{CurrentSurfaceTexture, Surface, SurfaceConfiguration},
};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, ModifiersState, PhysicalKey},
    window::{Fullscreen, Window, WindowId},
};

fn keyboard(key: KeyCode, repeat: bool, modifiers: ModifiersState) -> Option<Input> {
    if modifiers.control_key() || modifiers.alt_key() || modifiers.super_key() {
        return None;
    }
    Some(match key {
        KeyCode::ArrowLeft => Input::Left,
        KeyCode::ArrowRight => Input::Right,
        KeyCode::ArrowUp => Input::Up,
        KeyCode::ArrowDown => Input::Down,
        _ if repeat => return None,
        KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => Input::Confirm,
        KeyCode::Escape => Input::Back,
        KeyCode::Tab if modifiers.shift_key() => Input::Prev,
        KeyCode::Tab => Input::Next,
        KeyCode::KeyA => Input::Audio,
        KeyCode::KeyL => Input::Library,
        KeyCode::KeyF => Input::Filter,
        KeyCode::KeyR => Input::Reduce,
        KeyCode::KeyC => Input::Contrast,
        KeyCode::KeyT => Input::Transparency,
        _ => return None,
    })
}

fn button(action: Action) -> Option<Input> {
    Some(match action {
        Action::Left => Input::Left,
        Action::Right => Input::Right,
        Action::Up => Input::Up,
        Action::Down => Input::Down,
        Action::South => Input::Confirm,
        Action::East => Input::Back,
        Action::West => Input::Audio,
        Action::North => Input::Library,
        Action::View => Input::Filter,
        Action::Menu => Input::Reduce,
        Action::LeftStick => Input::CycleAppearance,
        Action::LeftShoulder => Input::Prev,
        Action::RightShoulder => Input::Next,
        _ => return None,
    })
}

// The shared adapter already compensates for stick drift and repeats the
// D-pad. Use hysteresis on top of it to pick one axis for diagonal movement.
#[derive(Default)]
struct Stick(Option<(Action, Instant)>);

impl Stick {
    fn sample(&mut self, now: Instant, v: Vec2) -> Option<Input> {
        let prev = self.0.map(|(dir, _)| dir);
        let x = v.x.abs();
        let y = v.y.abs();
        if x.max(y) < if prev.is_some() { 0.26 } else { 0.46 } {
            self.0 = None;
            return None;
        }
        let horizontal = match prev {
            Some(Action::Left | Action::Right) => y < x + 0.12,
            Some(Action::Up | Action::Down) => x > y + 0.12,
            _ => x > y,
        };
        let direction = match (horizontal, v.x < 0., v.y < 0.) {
            (true, true, _) => Action::Left,
            (true, false, _) => Action::Right,
            (false, _, true) => Action::Up,
            (false, _, false) => Action::Down,
        };
        let delay = match self.0 {
            Some((dir, next)) if dir == direction && now < next => return None,
            Some((dir, _)) if dir == direction => 90,
            _ => 365,
        };
        self.0 = Some((direction, now + Duration::from_millis(delay)));
        button(direction)
    }
}

fn scroll(delta: MouseScrollDelta, scale: f32) -> f32 {
    // winit reports movement of the content. The collection wants the
    // opposite, in layout points, including fractional trackpad steps.
    let (x, y) = match delta {
        MouseScrollDelta::LineDelta(x, y) => (x * 64., y * 64.),
        MouseScrollDelta::PixelDelta(p) => (p.x as f32 / scale, p.y as f32 / scale),
    };
    if y.abs() >= x.abs() { -y } else { -x }
}

enum Renderer {
    Studio(Box<Studio>),
    Application(Box<Host>),
}

struct Desktop {
    window: Arc<Window>,
    surface: Surface<'static>,
    config: SurfaceConfiguration,
    gpu: Gpu,
    renderer: Renderer,
    lost: Arc<AtomicBool>,
    size: Size,
    cursor: Option<Vec2>,
    modifiers: ModifiersState,
    focused: bool,
    occluded: bool,
    pad: Pad,
    stick: Stick,
    next_poll: Option<Instant>,
    retry: Option<Instant>,
    clock: Option<Instant>,
}

impl Desktop {
    fn new(el: &ActiveEventLoop, home: &mut Home) -> io::Result<Self> {
        let attr = Window::default_attributes()
            .with_title("Glass Lab • Home")
            .with_visible(!cfg!(test))
            .with_inner_size(LogicalSize::new(1152., 720.))
            .with_min_inner_size(LogicalSize::new(640., 400.));
        let window = Arc::new(el.create_window(attr).map_err(io::Error::other)?);
        Self::attach(window, home)
    }

    fn attach(window: Arc<Window>, home: &mut Home) -> io::Result<Self> {
        let instance = view::instance();
        let surface = instance
            .create_surface(window.clone())
            .map_err(io::Error::other)?;
        let gpu = home.graphics.gpu(&instance, Some(&surface))?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or_else(|| io::Error::other("No compatible display format"))?;
        config.format = config.format.add_srgb_suffix();
        config.present_mode = glass_lab::wgpu::PresentMode::Fifo;
        surface.configure(&gpu.device, &config);
        let renderer = if home.graphics.host {
            Renderer::Application(Box::new(Host::new(&gpu, config.format, home.graphics)?))
        } else {
            Renderer::Studio(Box::new(home.graphics.studio(&gpu, config.format)))
        };
        let lost = Arc::new(AtomicBool::new(false));
        let signal = lost.clone();
        let wake = Arc::downgrade(&window);
        gpu.device.set_device_lost_callback(move |reason, _| {
            if reason == glass_lab::wgpu::DeviceLostReason::Unknown {
                signal.store(true, Ordering::Release);
                if let Some(window) = wake.upgrade() {
                    window.request_redraw();
                }
            }
        });
        home.resize((size.width, size.height));
        let mut desktop = Self {
            focused: window.has_focus(),
            occluded: false,
            size: (size.width, size.height),
            window,
            surface,
            config,
            gpu,
            renderer,
            lost,
            cursor: None,
            modifiers: ModifiersState::empty(),
            pad: Pad::new(),
            stick: Stick::default(),
            next_poll: None,
            retry: None,
            clock: None,
        };
        desktop.sync_input(home);
        Ok(desktop)
    }

    fn visible(&self) -> bool {
        !self.occluded && self.size.0 > 0 && self.size.1 > 0
    }

    fn resize(&mut self, home: &mut Home, size: Size) {
        // A release from the old coordinate space must never confirm a new hit.
        self.cursor = None;
        home.input(Input::Cancel);
        self.size = size;
        home.resize(size);
        self.sync_input(home);
    }

    fn poll_deadline(&self, now: Instant) -> Instant {
        now + Duration::from_millis(if self.pad.connected() { 9 } else { 250 })
    }

    fn sync_input(&mut self, home: &mut Home) {
        let active = self.focused && self.visible();
        if !active {
            self.cursor = None;
            self.modifiers = ModifiersState::empty();
            self.stick = Stick::default();
            self.clock = None;
            self.retry = None;
            home.input(Input::Cancel);
        }
        // Drain queued taps on blur and require neutral controls on return.
        if cfg!(windows) && active != self.next_poll.is_some() {
            self.pad.poll(active);
            self.next_poll = active.then(|| self.poll_deadline(Instant::now()));
        }
    }

    fn redraw(&mut self, home: &mut Home) -> io::Result<()> {
        self.retry = None;
        if !self.visible() {
            return Ok(());
        }
        if self.size != (self.config.width, self.config.height) {
            (self.config.width, self.config.height) = self.size;
            self.surface.configure(&self.gpu.device, &self.config);
        }
        let texture = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(f) | CurrentSurfaceTexture::Suboptimal(f) => f,
            CurrentSurfaceTexture::Validation => {
                return Err(io::Error::other("Surface validation failed"));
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
        let dt = self.clock.map_or(0., |prev| (now - prev).as_secs_f32());
        let moving = home.step(dt);
        self.clock = moving.then_some(now);
        let target = texture.texture.create_view(&Default::default());
        match &mut self.renderer {
            Renderer::Studio(studio) => studio.draw(&self.gpu, &target, home.draw()),
            Renderer::Application(host) => host.render(&self.gpu, home, &target)?,
        }
        self.gpu.queue.present(texture);
        if moving {
            self.window.request_redraw();
        }
        Ok(())
    }

    fn toggle_fullscreen(&self) {
        let full = self.window.fullscreen().is_none();
        self.window
            .set_fullscreen(full.then_some(Fullscreen::Borderless(None)));
    }

    fn poll(&mut self, el: &ActiveEventLoop, home: &mut Home, now: Instant) {
        let connected = self.pad.connected();
        let mut motion = Vec2::ZERO;
        let mut changed = false;
        for action in self.pad.poll(true) {
            if let Action::Move(x, y) = action {
                motion = Vec2::new(x, y);
            } else if action == Action::RightStick {
                home.controller = true;
                self.toggle_fullscreen();
                changed = true;
            } else if let Some(input) = button(action) {
                home.controller = true;
                if home.input(input) {
                    el.exit();
                    return;
                }
                changed = true;
            }
        }
        if connected && !self.pad.connected() {
            home.input(Input::Cancel);
            changed = true;
        }
        // The pad produces no Move event at rest, so always sample the stick.
        if let Some(input) = self.stick.sample(now, motion)
            && !changed
        {
            home.controller = true;
            if home.input(input) {
                el.exit();
                return;
            }
            changed = true;
        }
        if changed {
            self.window.request_redraw();
        }
        self.next_poll = Some(self.poll_deadline(now));
    }
}

struct App {
    home: Home,
    desktop: Option<Desktop>,
    error: Option<io::Error>,
    recovering: bool,
}

impl App {
    fn detach(&mut self) {
        self.home.input(Input::Cancel);
        self.home.canvas.reset(self.home.size, self.home.scale());
        self.desktop = None;
    }

    fn recreate(&mut self) -> io::Result<()> {
        if self.recovering {
            return Err(io::Error::other(
                "Replacement device lost before first present",
            ));
        }
        let window = self.desktop.as_ref().unwrap().window.clone();
        // Retire the old swapchain before binding another one to this HWND.
        self.detach();
        self.recovering = true;
        let desktop = Desktop::attach(window, &mut self.home)?;
        desktop.window.request_redraw();
        self.desktop = Some(desktop);
        Ok(())
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.desktop.is_none() {
            match Desktop::new(el, &mut self.home) {
                Ok(desktop) => {
                    desktop.window.request_redraw();
                    self.desktop = Some(desktop);
                }
                Err(e) => {
                    self.error = Some(e);
                    el.exit();
                }
            }
        }
    }

    fn suspended(&mut self, el: &ActiveEventLoop) {
        self.detach();
        self.recovering = false;
        el.set_control_flow(ControlFlow::Wait);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(d) = &mut self.desktop else { return };
        if d.window.id() != id {
            return;
        }
        if matches!(event, WindowEvent::RedrawRequested)
            && d.visible()
            && d.lost.load(Ordering::Acquire)
        {
            if let Err(e) = self.recreate() {
                self.error = Some(e);
                el.exit();
            }
            return;
        }
        let home = &mut self.home;
        let input = match event {
            WindowEvent::CloseRequested => {
                el.exit();
                return;
            }
            WindowEvent::Focused(f) => {
                d.focused = f;
                d.sync_input(home);
                None
            }
            WindowEvent::Occluded(o) => {
                d.occluded = o;
                d.sync_input(home);
                None
            }
            WindowEvent::Resized(size) => {
                d.resize(home, (size.width, size.height));
                None
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                // Layout fits the physical target. The following Resized
                // event supplies the final extent when DPI changes it.
                let size = d.window.inner_size();
                d.resize(home, (size.width, size.height));
                None
            }
            WindowEvent::RedrawRequested => {
                if let Err(e) = d.redraw(home) {
                    self.error = Some(e);
                    el.exit();
                } else if d.visible() && d.retry.is_none() {
                    self.recovering = false;
                }
                return;
            }
            _ if !d.visible() || !d.focused => return,
            WindowEvent::ModifiersChanged(mods) => {
                d.modifiers = mods.state();
                return;
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state.is_pressed() => {
                let PhysicalKey::Code(key) = event.physical_key else {
                    return;
                };
                if key == KeyCode::F11 && !event.repeat {
                    d.toggle_fullscreen();
                    return;
                }
                if home.graphics.host
                    && !event.repeat
                    && d.modifiers.is_empty()
                    && matches!(key, KeyCode::F5 | KeyCode::F9 | KeyCode::KeyW)
                {
                    match key {
                        KeyCode::F9 => d.lost.store(true, Ordering::Release),
                        KeyCode::KeyW => home.artwork.wallpaper += 1,
                        KeyCode::F5 if home.modals.owner() == super::InputLayer::Base => {
                            if let Some(id) = home.selected() {
                                home.artwork.replace(id);
                            }
                        }
                        _ => return,
                    }
                    d.window.request_redraw();
                    return;
                }
                let Some(input) = keyboard(key, event.repeat, d.modifiers) else {
                    return;
                };
                Some(input)
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = Vec2::new(position.x as f32, position.y as f32);
                if d.cursor == Some(p) {
                    return;
                }
                d.cursor = Some(p);
                Some(Input::PointerMove(home.viewport().logical(p)))
            }
            WindowEvent::CursorLeft { .. } => {
                d.cursor = None;
                Some(Input::Cancel)
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                let Some(point) = d.cursor else { return };
                let p = home.viewport().logical(point);
                Some(if state.is_pressed() {
                    Input::PointerDown(p)
                } else {
                    Input::PointerUp(p)
                })
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let offset = scroll(delta, home.scale());
                if !offset.is_finite() || offset == 0. {
                    return;
                }
                Some(Input::Scroll(offset))
            }
            _ => return,
        };
        if let Some(input) = input {
            if !matches!(input, Input::Cancel | Input::Contrast | Input::Transparency) {
                home.controller = false;
            }
            if home.input(input) {
                el.exit();
                return;
            }
        }
        if d.visible() {
            d.window.request_redraw();
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let Some(d) = &mut self.desktop else { return };
        let now = Instant::now();
        if d.next_poll.is_some_and(|t| t <= now) {
            d.poll(el, &mut self.home, now);
        }
        if d.retry.is_some_and(|t| t <= now) {
            d.retry = None;
            d.window.request_redraw();
        }
        let next = d.next_poll.into_iter().chain(d.retry).min();
        el.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

pub(super) fn run(home: Home) -> io::Result<()> {
    let events = EventLoop::new().map_err(io::Error::other)?;
    let mut app = App {
        home,
        desktop: None,
        error: None,
        recovering: false,
    };
    events.run_app(&mut app).map_err(io::Error::other)?;
    app.error.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::dpi::PhysicalPosition;

    #[test]
    fn stick_click_cycles_all_appearances_without_losing_selection() {
        let mut home = Home::new(16);
        home.input(Input::Right);
        let selection = home.selected();
        for expected in [(true, false), (true, true), (false, true), (false, false)] {
            let input = button(Action::LeftStick).unwrap();
            assert!(!home.input(input));
            let a = home.draw().appearance();
            assert_eq!((a.increase_contrast, a.reduce_transparency), expected);
            assert_eq!(home.selected(), selection);
            assert!(!home.reduced);
        }
    }

    #[test]
    fn controller_and_keyboard_take_the_same_round_trip() {
        use super::super::Overlay;
        for controller in [false, true] {
            let mut home = Home::new(1_000);
            home.controller = controller;
            let mut dispatch = |key, pad| {
                let input = if controller {
                    button(pad)
                } else {
                    keyboard(key, false, ModifiersState::empty())
                };
                assert!(!home.input(input.unwrap()));
                for _ in 0..180 {
                    if !home.step(1. / 60.) {
                        break;
                    }
                }
                (home.library, home.selected(), home.overlay())
            };
            assert_eq!(
                dispatch(KeyCode::KeyL, Action::North),
                (true, Some(0), None)
            );
            assert_eq!(
                dispatch(KeyCode::ArrowRight, Action::Right),
                (true, Some(1), None)
            );
            assert_eq!(
                dispatch(KeyCode::Enter, Action::South),
                (true, Some(1), Some(Overlay::Details(1)))
            );
            assert_eq!(
                dispatch(KeyCode::Escape, Action::East),
                (true, Some(1), None)
            );
            assert_eq!(
                dispatch(KeyCode::Escape, Action::East),
                (false, Some(0), None)
            );
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires a Windows desktop and graphics adapter"]
    fn hidden_home_presents_both_pages_and_overlay() {
        use winit::platform::windows::EventLoopBuilderExtWindows;
        struct Check(usize);
        impl ApplicationHandler for Check {
            fn resumed(&mut self, el: &ActiveEventLoop) {
                let mut home = Home::new(1_000);
                let mut host = Desktop::new(el, &mut home).unwrap();
                for input in [
                    Input::Reduce,
                    Input::Library,
                    Input::Down,
                    Input::Confirm,
                    Input::Back,
                ] {
                    home.input(input);
                    host.redraw(&mut home).unwrap();
                    if host.retry.is_none() && home.drawn > 0 {
                        self.0 += 1;
                    }
                }
                host.gpu.wait();
                drop(host);
                home.graphics.host = true;
                let mut app = App {
                    home,
                    desktop: None,
                    error: None,
                    recovering: false,
                };
                app.resumed(el);
                let id = app.desktop.as_ref().unwrap().window.id();
                let send = |app: &mut App, event| {
                    app.window_event(el, id, event);
                    assert!(app.error.is_none(), "{:?}", app.error);
                };
                send(&mut app, WindowEvent::Focused(true));
                send(&mut app, WindowEvent::RedrawRequested);
                let key = app.home.selected().unwrap();
                let h = &mut app.home;
                let point = h.active().list.bounds(key).unwrap().center();
                h.input(Input::PointerDown(point));
                assert_eq!(h.active().list.pressed(), Some(key));
                send(&mut app, WindowEvent::Focused(false));
                assert!(app.home.active().list.pressed().is_none());
                send(&mut app, WindowEvent::Occluded(true));
                send(&mut app, WindowEvent::Resized((0, 0).into()));
                send(&mut app, WindowEvent::RedrawRequested);
                assert!(!app.desktop.as_ref().unwrap().visible());
                let size = app.desktop.as_ref().unwrap().window.inner_size();
                send(&mut app, WindowEvent::Resized(size));
                send(&mut app, WindowEvent::Occluded(false));
                send(&mut app, WindowEvent::Focused(true));
                app.desktop
                    .as_ref()
                    .unwrap()
                    .lost
                    .store(true, Ordering::Release);
                send(&mut app, WindowEvent::RedrawRequested);
                assert!(app.recovering);
                send(&mut app, WindowEvent::RedrawRequested);
                assert!(!app.recovering);
                assert_eq!(app.home.selected(), Some(key));
                let desktop = app.desktop.as_mut().unwrap();
                desktop.gpu.wait();
                let start = Instant::now();
                for _ in 0..8 {
                    desktop.redraw(&mut app.home).unwrap();
                    assert!(desktop.retry.is_none());
                }
                let ms = start.elapsed().as_secs_f64() * 1000. / 8.;
                desktop.gpu.wait();
                eprintln!(
                    "{} hidden {}x{} FIFO acquire through present, 8 warm frames, {ms:.3} ms/frame (CPU wall)",
                    desktop.gpu.name, size.width, size.height
                );
                app.suspended(el);
                assert!(app.desktop.is_none());
                app.resumed(el);
                let desktop = app.desktop.as_mut().unwrap();
                desktop.redraw(&mut app.home).unwrap();
                desktop.gpu.wait();
                assert_eq!(app.home.selected(), Some(key));
                el.exit();
            }
            fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
        }
        let mut check = Check(0);
        EventLoop::builder()
            .with_any_thread(true)
            .build()
            .unwrap()
            .run_app(&mut check)
            .unwrap();
        assert_eq!(check.0, 5);
    }

    #[test]
    fn repeat_is_reserved_for_navigation() {
        let no = ModifiersState::empty();
        assert!(matches!(
            keyboard(KeyCode::Tab, false, ModifiersState::SHIFT),
            Some(Input::Prev)
        ));
        assert!(matches!(
            keyboard(KeyCode::Tab, false, no),
            Some(Input::Next)
        ));
        assert!(keyboard(KeyCode::Tab, true, no).is_none());
        assert!(keyboard(KeyCode::Space, true, no).is_none());
        for (key, input) in [
            (KeyCode::KeyC, Input::Contrast),
            (KeyCode::KeyT, Input::Transparency),
        ] {
            assert_eq!(keyboard(key, false, no), Some(input));
            assert_eq!(keyboard(key, true, no), None);
            assert_eq!(keyboard(key, false, ModifiersState::CONTROL), None);
        }
        assert!(matches!(
            keyboard(KeyCode::ArrowDown, true, no),
            Some(Input::Down)
        ));
        assert!(matches!(button(Action::West), Some(Input::Audio)));
        assert!(matches!(button(Action::North), Some(Input::Library)));
        assert!(matches!(button(Action::East), Some(Input::Back)));
    }

    #[test]
    fn stick_repeats_and_rearms_after_release() {
        let mut stick = Stick::default();
        let t = Instant::now();
        assert!(stick.sample(t, Vec2::X * 0.2).is_none());
        assert!(matches!(stick.sample(t, Vec2::X), Some(Input::Right)));
        assert!(stick.sample(t, Vec2::new(0.61, 0.63)).is_none());
        let t = t + Duration::from_millis(365);
        assert!(matches!(stick.sample(t, Vec2::X), Some(Input::Right)));
        assert!(matches!(stick.sample(t, -Vec2::Y), Some(Input::Up)));
        assert!(stick.sample(t, Vec2::ZERO).is_none());
        assert!(matches!(stick.sample(t, -Vec2::Y), Some(Input::Up)));
    }

    #[test]
    fn trackpad_follows_dominant_axis_and_physical_scale() {
        assert_eq!(scroll(MouseScrollDelta::LineDelta(0., -1.), 2.), 64.);
        assert_eq!(scroll(MouseScrollDelta::LineDelta(2., -0.5), 1.), -128.);
        let delta = MouseScrollDelta::PixelDelta(PhysicalPosition::new(-1.5, 0.2));
        assert_eq!(scroll(delta, 2.), 0.75);
    }
}

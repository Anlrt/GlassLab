//! A demand-driven window for the same scene used in the PNG capture.
use super::Study;
use glass_lab::{
    optics::Vec2,
    view::{self, Gpu, Size, Studio},
    wgpu::{CurrentSurfaceTexture, Surface, SurfaceConfiguration},
};
use std::{
    io,
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{CursorIcon, Fullscreen, Window, WindowId},
};

struct View {
    window: Arc<Window>,
    surface: Surface<'static>,
    gpu: Gpu,
    studio: Studio,
    config: SurfaceConfiguration,
    size: Size,
    occluded: bool,
    focused: bool,
    over: bool,
    cursor: Option<Vec2>,
    pressed: bool,
    last: Option<Instant>,
    retry: Option<Instant>,
}

impl View {
    fn new(el: &ActiveEventLoop, study: &mut Study) -> io::Result<Self> {
        let monitor = el.primary_monitor();
        let initial = monitor.as_ref().map_or(PhysicalSize::new(1268, 488), |m| {
            let size = m.size();
            let scale = 0.84 * (size.width as f64 / 1902.).min(size.height as f64 / 732.);
            PhysicalSize::new(
                (1902. * scale).round() as u32,
                (732. * scale).round() as u32,
            )
        });
        let attrs = Window::default_attributes()
            .with_title(study.title())
            .with_inner_size(initial)
            .with_min_inner_size(PhysicalSize::new(
                initial.width.min(634),
                initial.height.min(244),
            ))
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
        config.present_mode = glass_lab::wgpu::PresentMode::Fifo;
        surface.configure(&gpu.device, &config);
        let studio = Studio::new(&gpu.device, config.format);
        study.resize((config.width, config.height));
        window.set_visible(true);
        window.request_redraw();
        Ok(Self {
            focused: window.has_focus(),
            window,
            surface,
            gpu,
            studio,
            config,
            size: (size.width, size.height),
            occluded: false,
            over: false,
            cursor: None,
            pressed: false,
            last: None,
            retry: None,
        })
    }

    fn visible(&self) -> bool {
        !self.occluded && self.size.0 > 0 && self.size.1 > 0
    }

    fn update_cursor(&self) {
        self.window.set_cursor(if self.pressed {
            CursorIcon::Grabbing
        } else if self.over {
            CursorIcon::Grab
        } else {
            CursorIcon::Default
        });
    }

    fn cancel(&mut self, study: &mut Study) {
        self.last = None;
        self.retry = None;
        self.over = false;
        self.pressed = false;
        study.cancel();
        study.pointer(None);
        self.update_cursor();
    }

    fn draw(&mut self, study: &mut Study) -> io::Result<()> {
        self.retry = None;
        if !self.visible() {
            return Ok(());
        }
        if self.size != (self.config.width, self.config.height) {
            (self.config.width, self.config.height) = self.size;
            self.surface.configure(&self.gpu.device, &self.config);
        }
        let frame = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(f) | CurrentSurfaceTexture::Suboptimal(f) => f,
            CurrentSurfaceTexture::Validation => {
                return Err(io::Error::other("Invalid display surface"));
            }
            status => {
                if matches!(
                    status,
                    CurrentSurfaceTexture::Lost | CurrentSurfaceTexture::Outdated
                ) {
                    self.surface.configure(&self.gpu.device, &self.config);
                }
                let ms = if matches!(status, CurrentSurfaceTexture::Occluded) {
                    250
                } else {
                    16
                };
                self.retry = Some(Instant::now() + Duration::from_millis(ms));
                self.last = None;
                return Ok(());
            }
        };
        let now = Instant::now();
        let dt = self
            .last
            .map_or(1. / 120., |t| (now - t).as_secs_f32().min(0.05));
        let animate = self.focused && study.step(dt);
        self.last = animate.then_some(now);
        self.studio.set_optical_model(study.model());
        self.studio.draw(
            &self.gpu,
            &frame.texture.create_view(&Default::default()),
            study.frame(self.size),
        );
        self.window.pre_present_notify();
        self.gpu.queue.present(frame);
        if animate {
            self.window.request_redraw();
        }
        Ok(())
    }
}

struct App {
    study: Study,
    view: Option<View>,
    error: Option<io::Error>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.view.is_none() {
            match View::new(el, &mut self.study) {
                Ok(view) => self.view = Some(view),
                Err(e) => {
                    self.error = Some(e);
                    el.exit();
                }
            }
        }
    }

    fn suspended(&mut self, el: &ActiveEventLoop) {
        if let Some(mut view) = self.view.take() {
            view.cancel(&mut self.study);
        }
        el.set_control_flow(ControlFlow::Wait);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(v) = &mut self.view else { return };
        if v.window.id() != id {
            return;
        }
        let study = &mut self.study;
        match event {
            WindowEvent::CloseRequested => return el.exit(),
            WindowEvent::RedrawRequested => {
                if let Err(e) = v.draw(study) {
                    self.error = Some(e);
                    el.exit();
                }
                return;
            }
            WindowEvent::Resized(size) => {
                v.size = (size.width, size.height);
                if size.width > 0 && size.height > 0 {
                    study.resize(v.size);
                    v.pressed = false;
                    v.over = study.pointer(v.cursor);
                    v.update_cursor();
                } else {
                    v.cancel(study);
                }
            }
            WindowEvent::Occluded(covered) => {
                v.occluded = covered;
                if covered {
                    v.cancel(study);
                }
            }
            WindowEvent::Focused(focused) => {
                v.focused = focused;
                if !focused {
                    v.cancel(study);
                }
            }
            _ if !v.visible() => return,
            WindowEvent::CursorMoved { position, .. } => {
                v.cursor = Some(Vec2::new(position.x as f32, position.y as f32));
                let over = study.pointer(v.cursor);
                if over != v.over {
                    v.over = over;
                    v.update_cursor();
                } else if !v.pressed && !over {
                    return;
                }
            }
            WindowEvent::CursorLeft { .. } if !v.pressed => {
                v.cursor = None;
                v.over = false;
                study.pointer(None);
                v.update_cursor();
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                v.over = study.pointer(v.cursor);
                v.pressed = state.is_pressed() && v.over;
                if state.is_pressed() {
                    study.press();
                } else {
                    study.release();
                }
                v.update_cursor();
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state.is_pressed() && !event.repeat => {
                let PhysicalKey::Code(key) = event.physical_key else {
                    return;
                };
                match key {
                    KeyCode::Escape if v.window.fullscreen().is_none() => return el.exit(),
                    KeyCode::F11 | KeyCode::Escape => {
                        let mode = v
                            .window
                            .fullscreen()
                            .is_none()
                            .then_some(Fullscreen::Borderless(None));
                        v.window.set_fullscreen(mode);
                    }
                    KeyCode::Space => study.play(),
                    KeyCode::KeyG => study.guides(),
                    KeyCode::KeyV => {
                        use view::OpticalModel;
                        study.model = match study.model {
                            OpticalModel::Projected => OpticalModel::Enhanced,
                            #[cfg(feature = "study-optics")]
                            OpticalModel::Enhanced => OpticalModel::Study,
                            _ => OpticalModel::Projected,
                        };
                        v.window.set_title(study.title());
                    }
                    KeyCode::KeyR => {
                        v.cancel(study);
                        study.reset();
                        study.resize(v.size);
                        v.over = study.pointer(v.cursor);
                        v.update_cursor();
                    }
                    _ => return,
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
        if v.retry.is_some_and(|t| t <= Instant::now()) {
            v.retry = None;
            v.window.request_redraw();
        }
        el.set_control_flow(v.retry.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

pub(super) fn run(study: Study) -> io::Result<()> {
    let events = EventLoop::new().map_err(io::Error::other)?;
    let mut app = App {
        study,
        view: None,
        error: None,
    };
    events.run_app(&mut app).map_err(io::Error::other)?;
    app.error.map_or(Ok(()), Err)
}

//! Device-bound state is discarded as one unit. Simulation, input and window
//! state stay in View so swap-chain failures cannot reset the user's scene.
use super::{Gpu, Studio, Window};
use glass_lab::{
    view::{self, Size},
    wgpu::{PresentMode, Surface, SurfaceConfiguration},
};
use std::{
    io,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

pub(super) struct Graphics {
    pub surface: Surface<'static>,
    pub gpu: Gpu,
    pub studio: Studio,
    pub live: Option<super::live::LiveBackdrop>,
    pub revision: Option<(u32, u32)>,
    config: SurfaceConfiguration,
    pub reconfigure: bool,
    // One signal per device. A callback from a retired device must never
    // invalidate its replacement, or call back into wgpu under a driver lock.
    fault: Arc<OnceLock<String>>,
}

impl Graphics {
    pub fn new(window: &Arc<Window>, size: Size) -> io::Result<Self> {
        let instance = view::instance();
        let surface = instance
            .create_surface(window.clone())
            .map_err(io::Error::other)?;
        let gpu = Gpu::new(&instance, Some(&surface))?;
        let mut config = surface
            .get_default_config(&gpu.adapter, size.0, size.1)
            .ok_or_else(|| io::Error::other("No compatible display format"))?;
        config.format = config.format.add_srgb_suffix();
        if !config.format.is_srgb() {
            return Err(io::Error::other("No compatible sRGB format"));
        }
        config.present_mode = PresentMode::AutoVsync;
        let fault = Arc::new(OnceLock::new());
        let lost = fault.clone();
        gpu.device.set_device_lost_callback(move |reason, message| {
            let _ = lost.set(format!("GPU device lost ({reason:?}): {message}"));
        });
        let error = fault.clone();
        gpu.device.on_uncaptured_error(Arc::new(move |e| {
            let _ = error.set(format!("GPU error: {e}"));
        }));
        let studio = Studio::new(&gpu.device, config.format);
        let mut graphics = Self {
            surface,
            config,
            gpu,
            studio,
            live: None,
            revision: None,
            reconfigure: true,
            fault,
        };
        graphics.prepare(size)?;
        Ok(graphics)
    }

    pub fn check(&self) -> io::Result<()> {
        match self.fault.get() {
            Some(msg) => Err(io::Error::other(msg.clone())),
            None => Ok(()),
        }
    }

    pub fn prepare(&mut self, size: Size) -> io::Result<()> {
        self.check()?;
        if self.reconfigure || (self.config.width, self.config.height) != size {
            (self.config.width, self.config.height) = size;
            self.surface.configure(&self.gpu.device, &self.config);
            self.check()?;
            self.reconfigure = false;
        }
        Ok(())
    }
}

impl super::View {
    // Hidden-window smoke test only. Retire this process's wgpu device, never
    // the adapter or driver. Exercise the same callback and retry as a loss.
    pub fn check_recovery(&mut self) -> io::Result<()> {
        let snapshot = |v: &Self| {
            (
                v.lab.active,
                v.lab.quick.open(),
                v.lab.photo,
                v.lab.backdrop,
                v.lab.show.palette,
                v.lab.layout.size,
                v.lab.profile,
                v.lab.optical_model,
                v.lab.hidden,
                v.lab.frozen,
                v.lab.auto,
            )
        };
        let state = snapshot(self);
        self.trim();
        if !self.repaint()? {
            return Err(io::Error::other("Target recreation failed"));
        }
        let g = self.graphics.as_ref().unwrap();
        g.gpu.wait();
        g.gpu.device.destroy();
        let _ = g.gpu.device.poll(glass_lab::wgpu::PollType::Poll);
        if g.check().is_ok() {
            return Err(io::Error::other("Device loss callback did not fire"));
        }
        if self.repaint()? || self.graphics.is_some() {
            return Err(io::Error::other("Retired device still active"));
        }
        let deadline = self
            .retry
            .deadline
            .ok_or_else(|| io::Error::other("Retry missing"))?;
        std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
        if !self.repaint()? || self.retry.deadline.is_some() || state != snapshot(self) {
            return Err(io::Error::other("Failed to restore the running scene"));
        }
        let g = self.graphics.as_ref().unwrap();
        g.gpu.wait();
        g.check()?;
        if g.studio.optical_model() != self.lab.optical_model {
            return Err(io::Error::other(
                "Optical model lost during device recovery",
            ));
        }
        self.suspend();
        if self.repaint()? || self.graphics.is_some() {
            return Err(io::Error::other("Suspended view still drawing"));
        }
        self.resume();
        if !self.repaint()? || state != snapshot(self) {
            return Err(io::Error::other("Failed to resume the running scene"));
        }
        let g = self.graphics.as_ref().unwrap();
        g.gpu.wait();
        if g.studio.optical_model() != self.lab.optical_model {
            return Err(io::Error::other("Optical model lost after resume"));
        }
        g.check()
    }
}

#[derive(Default)]
pub(super) struct Retry {
    pub deadline: Option<Instant>,
    failures: u8,
    delays: u8,
}

impl Retry {
    // A hidden or busy compositor can block indefinitely. Do not continuously
    // wake the CPU or run down the budget for actual device failures.
    pub fn defer(&mut self, now: Instant, occluded: bool) {
        let delay = if occluded { 250 } else { 16 << self.delays };
        self.deadline = Some(now + Duration::from_millis(delay));
        self.delays = (self.delays + 1).min(5);
    }

    pub fn failed(&mut self, now: Instant, cause: io::Error) -> io::Result<()> {
        if self.failures >= 6 {
            return Err(io::Error::other(format!("GPU recovery exhausted: {cause}")));
        }
        self.deadline = Some(now + Duration::from_millis(100 << self.failures));
        self.failures += 1;
        Ok(())
    }

    pub fn waiting(&self, now: Instant) -> bool {
        self.deadline.is_some_and(|at| now < at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loss_retries_are_delayed_bounded_and_reset_after_present() {
        let mut now = Instant::now();
        let mut retry = Retry::default();
        for ms in [100, 200, 400, 800, 1600, 3200] {
            retry.failed(now, io::Error::other("lost")).unwrap();
            assert!(retry.waiting(now + Duration::from_millis(ms - 1)));
            now += Duration::from_millis(ms);
            assert!(!retry.waiting(now));
        }
        assert!(retry.failed(now, io::Error::other("lost")).is_err());
        retry = Retry::default();
        retry.failed(now, io::Error::other("lost")).unwrap();
        assert!(!retry.waiting(now + Duration::from_millis(100)));
    }

    #[test]
    fn timeouts_slow_down_and_occlusion_never_exhausts_recovery() {
        let mut retry = Retry::default();
        let now = Instant::now();
        for ms in [16, 32, 64, 128, 256, 512, 512] {
            retry.defer(now, false);
            assert_eq!(retry.deadline, Some(now + Duration::from_millis(ms)));
        }
        for _ in 0..100 {
            retry.defer(now, true);
            assert_eq!(retry.deadline, Some(now + Duration::from_millis(250)));
        }
        retry.failed(now, io::Error::other("lost")).unwrap();
        assert_eq!(retry.deadline, Some(now + Duration::from_millis(100)));
    }
}

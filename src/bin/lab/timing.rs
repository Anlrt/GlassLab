//! Presentation cadence. Idle input never drives the animation clock.
use super::{Gpu, Lab, Window};
use std::{
    fs::File,
    io::{self, Write},
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Fps {
    start: Option<(Instant, usize, bool, bool)>,
    intervals: u32,
    value: u32,
}

impl Fps {
    pub fn presented(&mut self, lab: &Lab, now: Instant) -> u32 {
        if !lab.playing() {
            *self = Self::default();
            return 0;
        }
        let current = (now, lab.active, lab.layered, lab.hidden);
        let Some((start, scene, layers, hidden)) = self
            .start
            .filter(|&(_, s, l, h)| (s, l, h) == (lab.active, lab.layered, lab.hidden))
        else {
            self.start = Some(current);
            self.intervals = 0;
            self.value = 0;
            return 0;
        };
        // Count complete present-to-present intervals. The same instant
        // ends one sample and starts the next, with no acquire time overlap.
        self.intervals += 1;
        let elapsed = now - start;
        if elapsed >= Duration::from_millis(650) {
            self.value = (self.intervals as f64 / elapsed.as_secs_f64()).round() as u32;
            self.start = Some((now, scene, layers, hidden));
            self.intervals = 0;
        }
        self.value
    }
}

// Opt in only. No input contents or images. These are CPU wall times,
// including queue waits, not GPU timestamps or measured panel refreshes.
pub(super) struct FrameLog {
    file: File,
    window: Arc<Window>,
    start: Instant,
    since: Instant,
    last: Option<Instant>,
    repeats: u32,
    frames: u32,
    interrupted: bool,
    peaks: [Duration; 4],
    first_gap: Option<Duration>,
    first_encode: Option<Duration>,
    gaps: Vec<Duration>,
}

fn refresh_millihertz(window: &Window) -> u32 {
    window
        .current_monitor()
        .and_then(|m| m.refresh_rate_millihertz())
        .unwrap_or(0)
}

impl FrameLog {
    pub fn create(path: &Path, gpu: &Gpu, window: &Arc<Window>) -> io::Result<Self> {
        let mut file = File::create_new(path)?;
        writeln!(
            file,
            "# Glass Lab {} | {} | {} | {} mHz",
            env!("CARGO_PKG_VERSION"),
            gpu.name,
            gpu.adapter.get_info().name,
            refresh_millihertz(window)
        )?;
        writeln!(
            file,
            "time_ms,interval_ms,scene,auto,ui_visible,layered,focused,occluded,width,height,tab_repeats,presents,fps,max_gap_ms,max_acquire_ms,max_encode_ms,max_present_ms,p95_gap_ms,p99_gap_ms,interrupted,refresh_millihertz,mixer_open,optics,first_gap_ms,first_encode_ms"
        )?;
        let start = Instant::now();
        Ok(Self {
            file,
            window: Arc::clone(window),
            start,
            since: start,
            last: None,
            repeats: 0,
            frames: 0,
            interrupted: false,
            peaks: [Duration::ZERO; 4],
            first_gap: None,
            first_encode: None,
            gaps: Vec::with_capacity(256),
        })
    }

    pub fn tab_repeat(&mut self) {
        self.repeats += 1;
    }

    // A restore, resize or device rebuild breaks the sequence of visible
    // presents. Keep the row for diagnosis but mark it as unsuitable for FPS.
    pub fn interrupt(&mut self) {
        self.interrupted = true;
        self.last = None;
    }

    pub fn presented(&mut self, start: Instant, acquired: Instant, encoded: Instant, end: Instant) {
        // The display test changes scenes exactly between logging intervals.
        // Preserve the actual first frame separately from unrelated peak gaps.
        if self.frames == 0 {
            self.first_gap = self.last.map(|last| end - last);
            self.first_encode = Some(encoded - acquired);
        }
        let gap = if let Some(last) = self.last.replace(end) {
            self.gaps.push(end - last);
            end - last
        } else {
            Duration::ZERO
        };
        for (peak, dt) in
            self.peaks
                .iter_mut()
                .zip([gap, acquired - start, encoded - acquired, end - encoded])
        {
            *peak = (*peak).max(dt);
        }
        self.frames += 1;
    }

    pub fn sample(&mut self, lab: &mut Lab, focus: bool, occluded: bool) -> io::Result<bool> {
        let now = Instant::now();
        let interval = now - self.since;
        if interval < Duration::from_secs(1) {
            return Ok(false);
        }
        let [gap, wait, encode, present] = self.peaks.map(|d| d.as_secs_f64() * 1000.);
        let fps = self.frames as f64 / interval.as_secs_f64();
        self.gaps.sort_unstable();
        let p95 = percentile_ms(&self.gaps, 95);
        let p99 = percentile_ms(&self.gaps, 99);
        let hz = refresh_millihertz(&self.window);
        if lab.refresh_millihertz != 0 && lab.refresh_millihertz != hz {
            self.interrupt();
        }
        lab.refresh_millihertz = hz;
        let ms = |sample: Option<Duration>| {
            sample.map_or_else(String::new, |d| format!("{:.3}", d.as_secs_f64() * 1000.))
        };
        writeln!(
            self.file,
            "{},{},{},{},{},{},{},{},{},{},{},{},{fps:.2},{gap:.3},{wait:.3},{encode:.3},{present:.3},{p95:.3},{p99:.3},{},{hz},{},{:?},{},{}",
            (now - self.start).as_millis(),
            interval.as_millis(),
            lab.active + 1,
            lab.playing(),
            !lab.hidden,
            lab.layered,
            focus,
            occluded,
            lab.layout.size.0,
            lab.layout.size.1,
            self.repeats,
            self.frames,
            self.interrupted || occluded,
            lab.active == 4 && lab.quick.open(),
            lab.optical_model,
            ms(self.first_gap.take()),
            ms(self.first_encode.take())
        )?;
        self.gaps.clear();
        self.interrupted = false;
        if self.frames == 0 {
            self.last = None;
        }
        self.since = now;
        self.repeats = 0;
        self.frames = 0;
        self.peaks = [Duration::ZERO; 4];
        Ok(true)
    }
}

fn percentile_ms(sorted: &[Duration], percent: usize) -> f64 {
    let rank = (sorted.len() * percent).div_ceil(100);
    sorted
        .get(rank.saturating_sub(1))
        .map_or(0., |d| d.as_secs_f64() * 1000.)
}

/// Four complete intervals per phase. Revisit Layers after releasing its source.
/// The test never injects keystrokes or changes monitor settings.
#[derive(Default)]
pub(super) struct DisplayTest {
    samples: u32,
}

impl DisplayTest {
    pub fn step(&mut self, lab: &mut Lab) -> bool {
        use super::Hit;
        self.samples += 1;
        match self.samples {
            4 => lab.activate(Hit::Hide),
            8 => {
                lab.activate(Hit::Hide);
                lab.activate(Hit::Tab(1));
            }
            12 => lab.activate(Hit::Tab(2)),
            16 => lab.activate(Hit::Tab(3)),
            20 => lab.activate(Hit::Tab(4)),
            28 => lab.activate(Hit::Tab(super::showcase::INDEX)),
            32 => lab.activate(Hit::Palette(2)),
            36 => lab.activate(Hit::Tab(4)),
            40 => lab.activate(Hit::Tab(super::showcase::INDEX)),
            44 => lab.activate(Hit::Auto),
            _ => return false,
        }
        true
    }

    pub fn complete(&self) -> bool {
        self.samples >= 48
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Hit, View};
    use winit::keyboard::KeyCode;

    #[test]
    fn display_test_collects_complete_intervals_and_finishes_paused() {
        let mut lab = Lab::new((1920, 1080));
        lab.activate(Hit::Auto);
        let mut test = DisplayTest::default();
        for i in 0..48 {
            assert!(!test.complete());
            assert_eq!(lab.active, [0, 0, 1, 2, 3, 4, 4, 5, 5, 4, 5, 5][i / 4]);
            assert_eq!(lab.hidden, (4..8).contains(&i));
            assert_eq!(lab.playing(), i < 44);
            test.step(&mut lab);
        }
        assert!(test.complete());
    }

    #[test]
    fn percentiles_use_real_intervals_only() {
        let gaps: Vec<_> = (1..=100).map(Duration::from_millis).collect();
        assert_eq!(percentile_ms(&[], 95), 0.);
        assert_eq!(percentile_ms(&gaps, 95), 95.);
        assert_eq!(percentile_ms(&gaps, 99), 99.);
    }

    #[test]
    fn tab_hold_has_one_effect_and_no_repeat_redraws() {
        let mut lab = Lab::new((1280, 720));
        for playing in [false, true] {
            if playing {
                lab.activate(Hit::Auto);
            }
            let was_hidden = lab.hidden;
            assert!(View::keyboard(&mut lab, KeyCode::Tab, false));
            for _ in 0..60 {
                assert!(!View::keyboard(&mut lab, KeyCode::Tab, true));
                assert!(!View::keyboard(&mut lab, KeyCode::Space, true));
            }
            assert_ne!(lab.hidden, was_hidden);
            assert_eq!(lab.playing(), playing);
        }
        assert!(!View::keyboard(&mut lab, KeyCode::KeyQ, false));
        assert!(View::keyboard(&mut lab, KeyCode::ArrowDown, true));
    }

    #[test]
    fn fps_counts_whole_intervals_and_resets_on_pause_or_ui_change() {
        let mut lab = Lab::new((1280, 720));
        lab.activate(Hit::Auto);
        let mut meter = Fps::default();
        let mut now = Instant::now();
        for hz in [30, 60, 120, 144, 165, 240] {
            assert_eq!(meter.presented(&lab, now), 0);
            for _ in 0..2 * hz {
                now += Duration::from_secs_f64(1. / hz as f64);
                meter.presented(&lab, now);
            }
            assert_eq!(meter.value, hz);
            lab.activate(Hit::Hide);
        }
        lab.activate(Hit::Auto);
        assert_eq!(meter.presented(&lab, now), 0);
    }
}

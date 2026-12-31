//! Wall-clock timings for the normal window path, independent of GPU queries.
use super::{Duration, Instant, KeyCode, Panel, View, io};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::PathBuf,
};

pub(super) struct Replay {
    pub start: Instant,
    previous: Option<Instant>,
    warmed: bool,
    presses: u32,
    file: BufWriter<File>,
}

impl Replay {
    pub fn new(path: PathBuf) -> io::Result<Self> {
        let mut file = BufWriter::new(File::create(path)?);
        writeln!(
            file,
            "width,height,backend,phase,presses,elapsed_ms,acquire_ms,encode_submit_ms,present_ms,interval_ms"
        )?;
        Ok(Self {
            start: Instant::now(),
            previous: None,
            warmed: false,
            presses: 0,
            file,
        })
    }

    // All deadlines are absolute. A late presentation must not slow the input clock.
    pub fn tick(&mut self, now: Instant, panel: &mut Panel, view: &View) -> Option<Instant> {
        let at = |ms| self.start + Duration::from_millis(ms);
        if !self.warmed {
            if now < at(500) {
                return Some(at(500));
            }
            panel.state.show(false);
            self.warmed = true;
            view.window.request_redraw();
        }
        while self.presses < 32 {
            let next = at(1000 + u64::from(self.presses) * 125);
            if now < next {
                return Some(next);
            }
            panel.key(KeyCode::Tab, false);
            self.presses += 1;
            view.window.request_redraw();
        }
        (now < at(7000)).then(|| at(7000))
    }

    pub fn record(
        &mut self,
        view: &View,
        begin: Instant,
        acquired: Instant,
        submitted: Instant,
    ) -> io::Result<()> {
        let ms = |d: Duration| d.as_secs_f64() * 1000.;
        let present = ms(submitted.elapsed());
        let interval = self
            .previous
            .replace(begin)
            .map_or(0., |last| ms(begin - last));
        let elapsed = ms(begin - self.start);
        let phase = if elapsed < 1000. {
            "warm"
        } else if elapsed < 5000. {
            "tap"
        } else {
            "rest"
        };
        writeln!(
            self.file,
            "{},{},{},{},{},{:.4},{:.4},{:.4},{:.4},{:.4}",
            view.size.0,
            view.size.1,
            view.gpu.name,
            phase,
            self.presses,
            elapsed,
            ms(acquired - begin),
            ms(submitted - acquired),
            present,
            interval
        )
    }

    pub fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

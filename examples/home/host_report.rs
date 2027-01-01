//! Repeatable integration checks. All timings here are offscreen, never FPS.
use super::*;
use crate::{Input, semantics::Target};
use glass_lab::{
    semantics::Action,
    view::{self, Capture},
};
use std::{fs, io::Write, path::Path, time::Instant};

fn require(ok: bool, message: &'static str) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other(message))
    }
}

struct Trial {
    host: Host,
    target: Capture,
    gpu: Gpu,
}

impl Trial {
    fn new(home: &Home) -> io::Result<Self> {
        let gpu = home.graphics.gpu(&view::instance(), None)?;
        Ok(Self {
            host: Host::new(&gpu, RGBA, home.graphics)?,
            target: Capture::new(&gpu, home.size),
            gpu,
        })
    }

    fn sample(&mut self, home: &mut Home, out: &mut impl Write, phase: &str) -> io::Result<usize> {
        let start = Instant::now();
        let before = self.host.library.uploads;
        home.step(1. / 60.);
        self.host.render(&self.gpu, home, self.target.target())?;
        let submit = start.elapsed().as_secs_f64() * 1000.;
        self.gpu.wait();
        let complete = start.elapsed().as_secs_f64() * 1000.;
        let library = &self.host.library;
        let delta = library.uploads - before;
        let cache = &library.cache;
        require(
            cache.len() <= CAPACITY && cache.bytes() <= BUDGET,
            "Cache budget exceeded",
        )?;
        let mut fallback = 0;
        for (id, _) in home.active().list.visible() {
            let item = cache.get(id as u64, home.artwork.revision(id));
            if home.artwork.pending == Some(id) {
                require(item.is_none(), "Stale artwork displayed")?;
                fallback += 1;
            } else {
                require(
                    item.is_some_and(|c| c.id() == id as u64),
                    "Wrong card identity",
                )?;
            }
        }
        let info = self.gpu.adapter.get_info();
        writeln!(
            out,
            "{},{},{phase},{},{},{},{delta},{},{},{fallback},{},{},{submit:.3},{complete:.3},{},{},{},{:?},{},{},{}",
            self.gpu.name,
            home.favorites.len(),
            home.active().list.len(),
            home.drawn,
            home.active().list.visible().len(),
            cache.len(),
            cache.bytes(),
            home.size.0,
            home.size.1,
            crate::report::field(&info.name),
            crate::report::field(&format!("{} {}", info.driver, info.driver_info)),
            env!("CARGO_PKG_VERSION"),
            home.graphics.scale,
            self.gpu.device.features().contains(Features::SHADER_F16),
            home.graphics.appearance.increase_contrast,
            home.graphics.appearance.reduce_transparency
        )?;
        Ok(delta)
    }

    fn save(&self, dir: &Path, file: &str) -> io::Result<()> {
        self.target.save(&self.gpu, dir.join(file))
    }
}

fn validate_modal(home: &mut Home) -> io::Result<()> {
    let id = home
        .selected()
        .ok_or_else(|| io::Error::other("Missing selection"))?;
    let card = Target::Card { library: true, id };
    require(
        home.semantics().iter().any(|n| n.key == card && n.focused),
        "Missing focused card",
    )?;
    require(
        home.perform_semantic(card, Action::Activate),
        "Card activation failed",
    )?;
    home.step(0.);
    require(
        !home.perform_semantic(card, Action::Activate),
        "Modal input leaked to shelf",
    )?;
    home.input(Input::Back);
    home.step(0.);
    require(
        home.selected() == Some(id) && home.overlay().is_none(),
        "Modal restore failed",
    )
}

pub(crate) fn report(graphics: Graphics, dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let mut out = fs::File::create(dir.join("host.csv"))?;
    writeln!(
        out,
        "backend,cards,phase,items,painted,working_set,uploads,resident,resident_bytes,fallback,width,height,cpu_to_submit_ms,wall_through_wait_ms,adapter,driver,version,backdrop_scale,half_active,increase_contrast,reduce_transparency"
    )?;
    for count in [100, 1_000] {
        let mut home = Home::new(count);
        home.graphics = graphics;
        home.input(Input::Reduce);
        let mut trial = Trial::new(&home)?;
        trial.sample(&mut home, &mut out, "home")?;
        if count == 100 {
            trial.save(dir, "host-home.png")?;
        }
        // Warm both pipelines, then start with the same empty cover cache.
        trial.host.library.cache.clear();
        home.input(Input::Library);
        let cold = trial.sample(&mut home, &mut out, "cold")?;
        require(
            cold == home.active().list.visible().len(),
            "Incomplete initial upload",
        )?;
        require(
            trial.sample(&mut home, &mut out, "warm")? == 0,
            "Unchanged covers re-uploaded",
        )?;
        if count == 100 {
            trial.save(dir, "host-library.png")?;
        }
        home.input(Input::Scroll(83.5));
        trial.sample(&mut home, &mut out, "scroll")?;
        for i in [count / 3, 2 * count / 3, count - 1, 0] {
            home.active_mut().list.focus(i);
            trial.sample(&mut home, &mut out, "seek")?;
        }
        let id = 3;
        home.active_mut().list.focus(id);
        home.artwork.replace(id);
        home.artwork.pending = Some(id);
        require(
            trial.sample(&mut home, &mut out, "pending")? == 0,
            "Pending texture was uploaded",
        )?;
        if count == 100 {
            trial.save(dir, "host-pending.png")?;
        }
        home.active_mut()
            .list
            .try_set_items((0..count).rev())
            .map_err(io::Error::other)?;
        home.active_mut().list.focus(id);
        trial.sample(&mut home, &mut out, "reorder")?;
        home.input(Input::Filter);
        require(home.selected() == Some(id), "Filter lost the selected card")?;
        trial.sample(&mut home, &mut out, "filter")?;
        require(
            !trial.host.library.complete(
                &trial.gpu,
                &home.artwork,
                id,
                0,
                &landscape::pixels(id, 0),
            )?,
            "Late result accepted",
        )?;
        home.artwork.pending = None;
        require(
            trial.sample(&mut home, &mut out, "updated")? == 1,
            "Replacement must upload exactly once",
        )?;
        validate_modal(&mut home)?;
        let ready = trial.target.read(&trial.gpu)?;
        home.artwork.wallpaper += 1;
        drop(
            trial
                .host
                .encode(&trial.gpu, &mut home, trial.target.target())?,
        );
        trial.host.discard();
        require(
            trial.sample(&mut home, &mut out, "after_discard")? == 0,
            "Discard evicted covers",
        )?;
        let expected = trial.target.read(&trial.gpu)?;
        require(ready != expected, "Backdrop revision ignored")?;
        home.canvas.reset(home.size, home.scale());
        drop(trial);
        let mut next = Trial::new(&home)?;
        let restored = next.sample(&mut home, &mut out, "new_device")?;
        require(
            restored == home.active().list.visible().len() && home.selected() == Some(id),
            "Device restore failed",
        )?;
        require(
            expected == next.target.read(&next.gpu)?,
            "Frame changed across device recreation",
        )?;
        if count == 100 {
            next.save(dir, "host-restored.png")?;
            // Change both scale and column count, then restore the old grid.
            for size in [(1024, 768), (1440, 810)] {
                home.resize(size);
                let viewport = home.viewport();
                let list = &home.active().list;
                let point = list.bounds(id).unwrap().center();
                let pixel = viewport.physical(point).round();
                require(
                    list.hit(viewport.logical(pixel)) == Some(id),
                    "Scale changed hit target",
                )?;
                next.target = Capture::new(&next.gpu, size);
                next.sample(&mut home, &mut out, "resize")?;
            }
            require(
                expected == next.target.read(&next.gpu)?,
                "Resize round trip changed frame",
            )?;
        }
    }
    Ok(())
}

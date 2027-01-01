//! Offline controller-driven home screen and library using public Glass Lab APIs.
#![cfg_attr(
    all(windows, feature = "desktop", not(debug_assertions)),
    windows_subsystem = "windows"
)]
use glass_lab::{
    Transition,
    collection::{Cells, Collection, Layout},
    controls::{Event, GlassButton, GlassSlider, SegmentedControl},
    optics::{Animated, Appearance, Color, Glass, Material, Rect, Shape, Spring, Vec2},
    routing::{Direction, InputLayer, ModalStack, Source},
    ui::{Node, Phase, Ui, Value},
    view::{BackdropScale, Canvas, Composition, Drawing, Gpu, Ink, Size, Studio},
};
use std::io;

#[path = "home/art.rs"]
mod art;
#[path = "home/host.rs"]
mod host;
#[path = "home/report.rs"]
mod report;
#[path = "home/semantics.rs"]
mod semantics;
#[cfg(test)]
#[path = "home/semantics_tests.rs"]
mod semantics_tests;
#[cfg(test)]
#[path = "home/tests.rs"]
mod tests;
#[cfg(feature = "desktop")]
#[path = "home/window.rs"]
mod window;

fn main() -> io::Result<()> {
    let launch = std::time::Instant::now();
    let mut args = std::env::args_os().skip(1);
    let mut home = Home::new(1_000);
    let mut report = None;
    let mut compare = false;
    while let Some(arg) = args.next() {
        if arg == "--reduced-motion" {
            home.input(Input::Reduce);
        } else if arg == "--increase-contrast" {
            home.graphics.appearance.increase_contrast = true;
        } else if arg == "--reduce-transparency" {
            home.graphics.appearance.reduce_transparency = true;
        } else if arg == "--quarter-backdrop" {
            home.graphics.scale = BackdropScale::Quarter;
        } else if arg == "--half-color" {
            home.graphics.half_color = true;
        } else if arg == "--host" && report.is_none() {
            home.graphics.host = true;
        } else if (arg == "--report" || arg == "--appearance-report" || arg == "--host-report")
            && report.is_none()
            && !home.graphics.host
        {
            home.graphics.host = arg == "--host-report";
            compare = arg == "--appearance-report";
            report = Some(
                args.next()
                    .filter(|s| !s.to_string_lossy().starts_with("--"))
                    .ok_or_else(|| io::Error::other("Expected an output folder"))?,
            );
        } else {
            return Err(io::Error::other(
                "Use --reduced-motion, --increase-contrast, --reduce-transparency, --quarter-backdrop, --half-color and one of --host, --report FOLDER, --host-report FOLDER or --appearance-report FOLDER",
            ));
        }
    }
    if let Some(folder) = report {
        if home.graphics.host {
            return host::report(home.graphics, std::path::Path::new(&folder));
        }
        if compare {
            return report::appearance(&mut home, std::path::Path::new(&folder), launch);
        }
        return report::run(&mut home, std::path::Path::new(&folder));
    }
    #[cfg(feature = "desktop")]
    return window::run(home);
    #[cfg(not(feature = "desktop"))]
    Err(io::Error::other("Enable desktop or use --report FOLDER"))
}

#[derive(Clone, Copy, Default)]
struct Graphics {
    host: bool,
    scale: BackdropScale,
    half_color: bool,
    appearance: Appearance,
}

impl Graphics {
    fn gpu(
        self,
        instance: &glass_lab::wgpu::Instance,
        surface: Option<&glass_lab::wgpu::Surface<'_>>,
    ) -> io::Result<Gpu> {
        if self.half_color {
            Gpu::with_half_color(instance, surface)
        } else {
            Gpu::new(instance, surface)
        }
    }
    fn studio(self, gpu: &Gpu, format: glass_lab::wgpu::TextureFormat) -> Studio {
        let mut studio = Studio::new(&gpu.device, format);
        studio.set_backdrop_scale(self.scale);
        studio
    }
}

const ACCENT: u32 = 0x9affec;
const AUDIO_ROWS: [&str; 4] = ["Общая громкость", "Музыка", "Игры", "Голосовой чат"];
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(feature = "desktop"), allow(dead_code))]
enum Input {
    Left,
    Right,
    Up,
    Down,
    Confirm,
    Back,
    Audio,
    Library,
    Filter,
    Reduce,
    Contrast,
    Transparency,
    #[cfg(feature = "desktop")]
    CycleAppearance,
    Next,
    Prev,
    PointerMove(Vec2),
    PointerDown(Vec2),
    PointerUp(Vec2),
    Scroll(f32),
    Cancel,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Action {
    Pages,
    Audio,
    Filter,
    Details,
    Dismiss,
    Accept,
    Channel(usize),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Overlay {
    Details(usize),
    Quit,
    Audio,
}
#[derive(Default)]
struct Shelf {
    list: Collection<usize>,
    cells: Cells<usize, Animated>,
}
impl Shelf {
    fn animate(&mut self, dt: f32, reduced: bool) -> bool {
        let mut more = self.list.step(dt);
        let focus = self.list.focused();
        self.cells.sync(&self.list, |k| {
            Animated::new(if focus == Some(k) { 1. } else { 0. }, Spring::SNAPPY)
        });
        for (id, motion) in self.cells.iter_mut() {
            let target = if !self.list.is_dragging() && self.list.pressed() == Some(id) {
                0.4
            } else if focus == Some(id) {
                1.
            } else {
                0.
            };
            if reduced {
                motion.snap(target)
            } else {
                motion.animate_to(target, Spring::SNAPPY);
                more |= motion.step(dt)
            }
        }
        more
    }
}
struct Home {
    artwork: host::Artwork,
    graphics: Graphics,
    canvas: Composition,
    size: Size,
    shelves: [Shelf; 2],
    library: bool,
    favorites: Vec<bool>,
    filtered: bool,
    reduced: bool,
    header: Ui<'static, Action>,
    popup: Ui<'static, Action>,
    modals: ModalStack<Overlay, usize>,
    slide: Transition,
    page: Transition,
    channels: [f32; 4],
    dragging_shelf: bool,
    scroll_point: Option<Vec2>,
    drawn: usize,
    controller: bool,
    exit: bool,
    was_favorite: bool,
}
fn inside(r: Rect, p: Vec2) -> bool {
    p.x >= r.x && p.x < r.x + r.width && p.y >= r.y && p.y < r.y + r.height
}
fn button(
    action: Action,
    rect: Rect,
    label: &'static str,
    selected: bool,
) -> Node<'static, Action> {
    let material = if selected {
        Material::regular().tinted(Color::hex(0x007077).with_alpha(0.14))
    } else {
        Material::regular()
    };
    Node::new(
        action,
        rect,
        GlassButton::new(label)
            .material(material)
            .interactive()
            .accent(0xf6faff),
    )
}

impl Home {
    fn new(count: usize) -> Self {
        let size = (1440, 810);
        let mut h = Self {
            artwork: host::Artwork::default(),
            graphics: Graphics::default(),
            canvas: Composition::new(size, 1.),
            size,
            shelves: Default::default(),
            library: false,
            favorites: (0..count).map(|id| matches!(id % 13, 0 | 3 | 5)).collect(),
            filtered: false,
            reduced: false,
            header: Ui::default(),
            popup: Ui::default(),
            modals: ModalStack::default(),
            slide: Transition::default(),
            page: Transition::default(),
            channels: [0.70, 0.55, 0.80, 0.40],
            dragging_shelf: false,
            scroll_point: None,
            drawn: 0,
            controller: false,
            exit: false,
            was_favorite: false,
        };
        h.shelves[0].list.set_items(0..count.min(16));
        h.refresh_filter();
        h.resize(size);
        h
    }
    fn viewport(&self) -> glass_lab::Viewport {
        glass_lab::Viewport::fit(self.size, Vec2::new(1136., 810.)).expect("nonempty home")
    }
    fn scale(&self) -> f32 {
        self.viewport().scale()
    }
    fn screen(&self) -> Rect {
        self.viewport().bounds()
    }
    fn frame(&self) -> Rect {
        let s = self.screen();
        Rect::centered(
            s.center(),
            Vec2::new((s.width - 136.).min(1610.), s.height.min(1300.)),
        )
    }
    fn active(&self) -> &Shelf {
        &self.shelves[usize::from(self.library)]
    }
    fn active_mut(&mut self) -> &mut Shelf {
        &mut self.shelves[usize::from(self.library)]
    }
    fn selected(&self) -> Option<usize> {
        self.active().list.focused()
    }
    fn refresh_filter(&mut self) {
        let f = &self.favorites;
        self.shelves[1]
            .list
            .set_items((0..f.len()).filter(|&i| !self.filtered || f[i]));
    }
    fn resize(&mut self, size: Size) {
        if size.0 == 0 || size.1 == 0 {
            return;
        }
        self.size = size;
        let r = self.frame();
        let cols = ((r.width + 14.) / 216.).floor().max(3.) as usize;
        self.shelves[0].list.set_layout(
            Rect::new(r.x, r.y + r.height - 303., r.width, 218.),
            Layout::carousel(245., 10.),
        );
        self.shelves[1].list.set_layout(
            Rect::new(r.x, r.y + 194., r.width, r.height - 272.),
            Layout::grid(cols, 181., 10.),
        );
        self.sync_header();
        self.sync_popup();
        self.step(0.);
    }
    fn sync_header(&mut self) {
        use Action::*;
        let r = self.frame();
        let x = r.center().x;
        let y = r.y + 34.;
        let right = r.x + r.width;
        let side = if self.library {
            button(
                Filter,
                Rect::new(right - 208., r.y + 123., 202., 48.),
                if self.filtered {
                    "Показать все"
                } else {
                    "Избранное"
                },
                self.filtered,
            )
        } else {
            button(
                Details,
                Rect::new(r.x + 6., r.y + 0.5 * (r.height - 810.) + 347., 212., 56.),
                "Подробнее",
                true,
            )
            .enabled(self.selected().is_some())
        };
        self.header.sync(
            [
                Node::new(
                    Pages,
                    Rect::new(x - 192., y - 10., 384., 70.),
                    SegmentedControl::new(&["Главная", "Библиотека"], usize::from(self.library))
                        .inset(Vec2::splat(6.))
                        .on_glass()
                        .accent(ACCENT),
                ),
                button(
                    Audio,
                    Rect::new(right - 165., y - 3., 159., 56.),
                    "Звук",
                    self.modals.owner() == InputLayer::Modal(Overlay::Audio),
                ),
                side,
            ],
            self.reduced,
        );
    }
    fn overlay(&self) -> Option<Overlay> {
        self.modals.top()
    }
    fn overlay_target(&self) -> Rect {
        let r = self.frame();
        if self.overlay() == Some(Overlay::Audio) {
            Rect::new(r.x + r.width - 480., r.y + 105., 474., 425.)
        } else {
            Rect::centered(r.center(), Vec2::new(562., 292.))
        }
    }
    fn overlay_bounds(&self) -> Rect {
        let end = self.overlay_target();
        let from = if self.overlay() == Some(Overlay::Audio) {
            self.header.bounds(Action::Audio).unwrap()
        } else {
            Rect::centered(end.center(), Vec2::new(68., 42.))
        };
        self.slide.frame(from, end)
    }
    fn sync_popup(&mut self) {
        use Action::*;
        let Some(overlay) = self.overlay() else {
            return;
        };
        // Keep controls in panel coordinates. Painting and picking share the
        // animated origin, even when the host changes scale mid-gesture.
        match overlay {
            Overlay::Quit => self.popup.sync(
                [
                    button(Dismiss, Rect::new(40., 193., 220., 55.), "Отмена", false),
                    button(Accept, Rect::new(280., 193., 242., 55.), "Выйти", true),
                ],
                self.reduced,
            ),
            Overlay::Details(id) => {
                let label = if self.was_favorite {
                    "Убрать из избранного"
                } else {
                    "В избранное"
                };
                self.popup.sync(
                    [
                        button(Dismiss, Rect::new(40., 193., 154., 55.), "Отмена", false),
                        button(Accept, Rect::new(212., 193., 310., 55.), label, true)
                            .enabled(self.favorites.get(id).is_some()),
                    ],
                    self.reduced,
                );
            }
            Overlay::Audio => {
                self.popup.sync(
                    self.channels
                        .iter()
                        .enumerate()
                        .map(|(i, &v)| {
                            Node::new(
                                Channel(i),
                                Rect::new(49., 118. + 76. * i as f32, 376., 34.),
                                GlassSlider::new(v)
                                    .interactive()
                                    .thumb_size(Vec2::new(42., 28.))
                                    .track_height(15.)
                                    .increment(0.05)
                                    .accent(ACCENT),
                            )
                        })
                        .chain([button(
                            Dismiss,
                            Rect::new(317., 22., 121., 43.),
                            "Готово",
                            true,
                        )]),
                    self.reduced,
                );
            }
        }
    }
    fn cancel(&mut self) {
        self.modals.route(Event::Cancel);
        self.cancel_controls();
    }
    fn cancel_controls(&mut self) {
        self.scroll_point = None;
        self.dragging_shelf = false;
        self.active_mut().list.cancel();
        self.popup.input(Event::Cancel);
        self.header.input(Event::Cancel);
        self.header.drain().for_each(drop);
        self.popup.drain().for_each(drop);
    }
    fn show(&mut self, overlay: Overlay) {
        // Home owns a single popup plane. It can reverse an exit in place.
        if self.overlay().is_some_and(|visible| visible != overlay)
            || !self.modals.open(overlay, self.selected())
        {
            return;
        }
        self.cancel_controls();
        if let Overlay::Details(id) = overlay {
            self.was_favorite = self.favorites.get(id) == Some(&true);
        }
        self.slide.set(true);
        self.sync_header();
        self.sync_popup();
        self.popup.focus(Some(match overlay {
            Overlay::Audio => Action::Channel(0),
            _ => Action::Dismiss,
        }));
        if self.reduced {
            self.slide.settle()
        }
    }
    fn dismiss(&mut self) {
        if self.modals.begin_close().is_none() {
            return;
        }
        self.cancel_controls();
        self.slide.set(false);
        if self.reduced {
            self.slide.settle();
            self.finish_dismissal();
        }
        self.sync_header();
    }
    fn finish_dismissal(&mut self) {
        let Some(token) = self.modals.closing() else {
            return;
        };
        let shelf = &mut self.shelves[usize::from(self.library)].list;
        let fallback = shelf.focused();
        if let Some(restore) =
            self.modals
                .finish_close(token, |key| shelf.bounds(key).is_some(), fallback)
        {
            self.popup.focus(None);
            if let Some(key) = restore.key {
                if Some(key) == fallback {
                    shelf.reveal_focused();
                } else {
                    shelf.focus(key);
                }
            }
        }
    }
    fn switch(&mut self, library: bool) {
        self.cancel();
        self.library = library;
        self.page.set(library);
        if self.reduced {
            self.page.settle();
        }
        self.sync_header();
    }
    fn activate(&mut self, a: Action) {
        use Action::*;
        match a {
            Pages => self.switch(!self.library),
            Audio => self.show(Overlay::Audio),
            Details => {
                if let Some(id) = self.selected() {
                    self.show(Overlay::Details(id))
                }
            }
            Dismiss => self.dismiss(),
            Accept if self.overlay() == Some(Overlay::Quit) => self.exit = true,
            Accept => {
                if let Some(Overlay::Details(id)) = self.overlay() {
                    if let Some(flag) = self.favorites.get_mut(id) {
                        *flag = !*flag;
                        self.refresh_filter();
                    }
                    self.dismiss();
                }
            }
            Filter => {
                self.cancel();
                self.filtered = !self.filtered;
                self.refresh_filter();
                self.sync_header();
            }
            Channel(_) => {}
        }
    }
    fn flush(&mut self) {
        let ui = if self.overlay().is_some() {
            &mut self.popup
        } else {
            &mut self.header
        };
        let mut action = None;
        for c in ui.drain().filter(|c| c.phase == Phase::Commit) {
            match (c.key, c.value) {
                (Action::Channel(i), Value::Number(v)) => self.channels[i] = v,
                (Action::Pages, Value::Index(i)) if i != usize::from(self.library) => {
                    action = Some(Action::Pages);
                }
                (a, Value::Action) => action = Some(a),
                _ => {}
            }
        }
        if let Some(a) = action {
            self.activate(a);
        }
    }
    fn controls_visible(&self) -> bool {
        let r = self.overlay_bounds();
        let target = self.overlay_target();
        r.width >= target.width - 36. && r.height >= target.height - 32.
    }
    fn popup_input(&mut self, input: Input, overlay: Overlay) {
        use Input::*;
        let audio = overlay == Overlay::Audio;
        let source = if self.controller {
            Source::Controller
        } else {
            Source::Keyboard
        };
        let ui = &mut self.popup;
        match input {
            Back => {
                self.dismiss();
                return;
            }
            Audio if audio => {
                self.dismiss();
                return;
            }
            Left | Right if matches!(ui.focused(), Some(Action::Channel(_))) => ui.action(
                Event::Step(if input == Left { -1 } else { 1 }),
                source,
                true,
            ),
            Left | Up | Prev | Right | Down | Next => {
                let prev = matches!(input, Left | Up | Prev);
                let len = if audio { 5 } else { 2 };
                let at = match ui.focused() {
                    Some(Action::Channel(i)) => i,
                    Some(Action::Dismiss) if audio => 4,
                    Some(Action::Accept) => 1,
                    _ => 0,
                };
                let next = if prev {
                    (at + len - 1) % len
                } else {
                    (at + 1) % len
                };
                ui.focus(Some(match (audio, next) {
                    (true, 4) | (false, 0) => Action::Dismiss,
                    (true, i) => Action::Channel(i),
                    _ => Action::Accept,
                }));
            }
            Confirm if audio && matches!(ui.focused(), Some(Action::Channel(_))) => {
                self.dismiss();
                return;
            }
            Confirm => ui.action(Event::Activate, source, false),
            PointerDown(p) | PointerMove(p) | PointerUp(p) => {
                let r = self.overlay_bounds();
                if matches!(input, PointerDown(_)) && !self.controls_visible() {
                    return;
                }
                if matches!(input, PointerDown(_)) && !inside(r, p) {
                    self.dismiss();
                    return;
                }

                let p = p - r.center()
                    + 0.5 * Vec2::new(self.overlay_target().width, self.overlay_target().height);
                self.popup.input(match input {
                    PointerDown(_) => Event::Press(p),
                    PointerUp(_) => Event::Release(p),
                    _ => Event::Move(p),
                });
            }
            _ => {}
        }
        self.flush()
    }
    fn input(&mut self, input: Input) -> bool {
        use Input::*;
        // Presentation shortcuts work even during modal capture. They do
        // not steal hover, reset a preview or rebuild the focused controls.
        let appearance = &mut self.graphics.appearance;
        match input {
            // A stick click advances one setting at a time and reaches
            // every combination, even after keyboard or command-line input.
            #[cfg(feature = "desktop")]
            CycleAppearance => {
                if appearance.increase_contrast == appearance.reduce_transparency {
                    appearance.increase_contrast ^= true;
                } else {
                    appearance.reduce_transparency ^= true;
                }
                return false;
            }
            Contrast => {
                appearance.increase_contrast = !appearance.increase_contrast;
                return false;
            }
            Transparency => {
                appearance.reduce_transparency = !appearance.reduce_transparency;
                return false;
            }
            _ => {}
        }
        if !matches!(
            input,
            PointerMove(_) | PointerUp(_) | PointerDown(_) | Scroll(_)
        ) {
            self.scroll_point = None;
        }
        if input == Cancel {
            self.cancel();
            return false;
        }
        if input == Reduce {
            self.reduced = !self.reduced;
            for shelf in &mut self.shelves {
                shelf.list.set_reduced_motion(self.reduced)
            }
            self.sync_header();
            self.sync_popup();
            self.step(0.);
            return false;
        }
        let owner = match input {
            PointerDown(p) => self.modals.route(Event::Press(p)),
            PointerMove(p) => self.modals.route(Event::Move(p)),
            PointerUp(p) => self.modals.route(Event::Release(p)),
            _ => self.modals.owner(),
        };
        match owner {
            InputLayer::Blocked => {
                // Only the outgoing panel's shortcut can reverse its exit.
                if input == Audio && self.overlay() == Some(Overlay::Audio) {
                    self.show(Overlay::Audio);
                }
                return false;
            }
            InputLayer::Modal(overlay) => {
                self.popup_input(input, overlay);
                return self.exit;
            }
            InputLayer::Base => {}
        }
        match input {
            Back if self.library => self.switch(false),
            Back => self.show(Overlay::Quit),
            Audio => self.activate(Action::Audio),
            Library => self.switch(!self.library),
            Filter => {
                if !self.library {
                    self.switch(true)
                }
                self.activate(Action::Filter)
            }
            Confirm => {
                if let Some(key) = self.selected() {
                    self.active_mut().list.focus(key);
                    self.activate(Action::Details);
                }
            }
            Up | Down if !self.library => self.switch(true),
            Left | Right | Up | Down | Next | Prev => {
                self.cancel();
                self.active_mut().list.navigate(match input {
                    Left => Direction::Left,
                    Right => Direction::Right,
                    Up => Direction::Up,
                    Down => Direction::Down,
                    Prev => Direction::Previous,
                    _ => Direction::Next,
                });
            }
            Scroll(delta) => {
                self.active_mut().list.scroll_by(delta);
            }
            PointerDown(p) => {
                self.scroll_point = Some(p);
                if inside(self.active().list.viewport(), p) {
                    self.dragging_shelf = true;
                    self.active_mut().list.press(p);
                } else {
                    self.header.input(Event::Press(p));
                }
            }
            PointerMove(p) => {
                self.scroll_point = Some(p);
                if self.dragging_shelf {
                    self.active_mut().list.drag(p)
                } else {
                    self.header.input(Event::Move(p))
                }
            }
            PointerUp(p) => {
                if self.dragging_shelf {
                    self.dragging_shelf = false;
                    if let Some(id) = self.active_mut().list.release(p) {
                        self.show(Overlay::Details(id));
                        return false;
                    }
                } else {
                    self.header.input(Event::Release(p))
                }
            }
            Cancel | Reduce | Contrast | Transparency => unreachable!(),
            #[cfg(feature = "desktop")]
            CycleAppearance => unreachable!(),
        }
        self.flush();
        false
    }
    fn step(&mut self, dt: f32) -> bool {
        if self.reduced {
            self.slide.settle();
            self.page.settle();
        }
        let mut moving = self.header.step(dt) | self.page.advance(dt);
        if self.overlay().is_some() {
            let active = self.slide.advance(dt);
            if !active && !self.slide.open() {
                self.finish_dismissal();
            } else {
                moving |= active | self.popup.step(dt);
            }
        }
        let reduce = self.reduced;
        moving | self.active_mut().animate(dt, reduce)
    }
}

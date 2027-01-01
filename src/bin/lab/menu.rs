//! An anchored button, its expanding panel and a transient focus lens.
use super::{
    draw::{MINT, box_at, icon},
    model::{Hit, Lab},
};
use glass_lab::{
    KeyedContent, Morph,
    controls::{Event, GlassMenu},
    optics::{Glass, Rect, Vec2},
    routing::Source,
    ui::{Node, Phase, Ui, Value},
    view::{Drawing, Ink},
};

const WIDTH: f32 = 366.;
const HEIGHT: f32 = 292.;
const ROW_PITCH: f32 = 63.;
const ROW_SIZE: Vec2 = Vec2::new(318., 54.);
const ANCHOR: Vec2 = Vec2::new(0., 100.);
const ITEMS: [(Slot, &str, u32); 3] = [
    (Slot::Aurora, "Аврора", 0x83ddff),
    (Slot::Sunset, "Закат", 0xff9b82),
    (Slot::Grid, "Координатная сетка", 0x7b88ae),
];
const LABELS: [&str; 3] = [ITEMS[0].1, ITEMS[1].1, ITEMS[2].1];
const SLOTS: [Slot; 4] = [Slot::Heading, ITEMS[0].0, ITEMS[1].0, ITEMS[2].0];
const ROWS: Rect = Rect::new(0., 0., ROW_SIZE.x, ROW_PITCH * ITEMS.len() as f32);

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn swatch(rgb: u32, amount: f32) -> u32 {
    let channel = |shift: u32| {
        let target = ((rgb >> shift) & 255) as f32;
        (255. + (target - 255.) * amount).round() as u32
    };
    (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

pub struct MenuMotion {
    children: KeyedContent<Slot, 4>,
    ui: Ui<'static, Hit>,
    pub hovered: Option<u32>,
}

impl Default for MenuMotion {
    fn default() -> Self {
        let mut ui = Ui::default();
        ui.sync(
            [Node::new(Hit::Menu, ROWS, GlassMenu::new(&LABELS, 0))],
            false,
        );
        Self {
            children: KeyedContent::default(),
            ui,
            hovered: None,
        }
    }
}

impl MenuMotion {
    fn control(&self) -> &GlassMenu<'static> {
        self.ui
            .get::<GlassMenu>(Hit::Menu)
            .expect("background menu")
    }

    fn target(&mut self, backdrop: u32, row: Option<u32>) {
        // A custom photo has no swatch. Navigation then starts at the last
        // built-in row, while only the actual backdrop gets a checkmark.
        let selected = (backdrop as usize).min(ITEMS.len() - 1);
        let menu = self.control();
        let current = menu.marker().shown().then_some(menu.preview() as u32);
        if menu.value() == selected && row == current {
            return;
        }
        self.ui.set_value(Hit::Menu, Value::Index(selected));
        // Hit testing already followed the deformed rows. Feed the center
        // of the matching local row, even while the parent is moving.
        let event = row.map_or(Event::Cancel, |i| {
            Event::Move(Vec2::new(ROWS.center().x, (i as f32 + 0.5) * ROW_PITCH))
        });
        self.ui.send(Hit::Menu, event);
        // This preview came from the host, including scripted demo motion.
        drop(self.ui.drain());
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Heading,
    Aurora,
    Sunset,
    Grid,
}

impl Lab {
    fn paper_action(&mut self, row: Option<u32>, event: Event) -> Option<u32> {
        let source = if self.pad_focus {
            Source::Controller
        } else {
            Source::Keyboard
        };
        let motion = &mut self.menu_motion;
        motion.target(self.backdrop, row);
        motion.ui.action(event, source, false);
        motion
            .ui
            .drain()
            .find_map(|change| match (event, change.phase, change.value) {
                (Event::Step(_), Phase::Preview, Value::Index(i))
                | (Event::Activate, Phase::Commit, Value::Index(i)) => Some(i as u32),
                _ => None,
            })
    }

    pub(super) fn step_paper(&mut self, step: i32) {
        let row = self.menu_motion.hovered.take().or(self.selected_paper);
        self.selected_paper = self.paper_action(row, Event::Step(step));
    }

    pub(super) fn pick_paper(&mut self, id: u32) {
        // Re-selecting the same row emits no change, including the last
        // built-in row when a custom photo is active.
        self.backdrop = self
            .paper_action(Some(id), Event::Activate)
            .unwrap_or_else(|| self.menu_motion.control().value() as u32);
    }

    pub fn menu_shape(&self) -> Morph {
        self.menu.morph(
            Rect::centered(ANCHOR, Vec2::splat(82.)),
            box_at(0., 0., WIDTH, HEIGHT),
            41.,
            40.,
        )
    }

    pub fn advance_menu(&mut self, dt: f32, t: f32, velocity: Vec2) -> bool {
        let motion = &mut self.menu_motion;
        let open = self.active == 2 && self.menu.open();
        let demo = if self.auto && open {
            Some(match t % 3.6 {
                x if (0.50..0.92).contains(&x) => 1,
                x if (0.92..1.37).contains(&x) => 2,
                _ => 0,
            })
        } else {
            None
        };
        // The applied background owns its label color, never the hover lens.
        // Directional navigation and the scripted demo supply explicit focus.
        let row = demo.or(motion.hovered).or(self.selected_paper);
        motion.target(self.backdrop, row.filter(|_| open));
        let v = if self.active == 2 {
            velocity
        } else {
            Vec2::ZERO
        };
        // The palette ID follows its label, independently of display order.
        motion.ui.step(dt) | motion.children.sync(SLOTS, dt, &self.menu, v, false)
    }

    pub fn draw_menu(&mut self, f: &mut Drawing, parent: &Glass, morph: f32, slide: f32) {
        let motion = &self.menu_motion;
        let poses = motion.children.sample(&self.menu, -ANCHOR);
        let body = parent.rect;
        let center = body.center();
        let fit = (body.width / WIDTH).min(body.height / HEIGHT);
        let ink = &mut f.ink;
        let progress = self.menu.progress();
        let lift = smooth(progress / 0.78);

        // Resolve anchors against the same moving surface used for hit testing.
        // Leave a margin for the curved shoulders during the narrowest phase.
        let mut rows = [Rect::new(0., 0., 0., 0.); 3];
        for (i, mut pose) in poses.into_iter().enumerate() {
            let alpha = pose.opacity * morph;
            let unit = fit * pose.scale;
            pose.offset *= fit;
            let y = if i == 0 {
                -100.
            } else {
                -34. + (i - 1) as f32 * ROW_PITCH
            };
            let at = |x| pose.position(parent, Vec2::new(x, y) * fit);
            let white = Ink(0xffffff, alpha);
            if i == 0 {
                if alpha <= 0.001 {
                    continue;
                }
                ink.morph_text(
                    "Выберите фон",
                    at(-147.).into(),
                    24.,
                    white,
                    unit,
                    pose.bend,
                    pose.softness,
                );
                let close = at(140.);
                icon(ink, "close", close.x, close.y, 23. * unit, white);
                continue;
            }

            let j = i - 1;
            let (_, name, color) = ITEMS[j];
            let row = Rect::centered(at(0.), ROW_SIZE * unit);
            rows[j] = row;
            // The ellipsis itself becomes the three swatches. Fan out early
            // enough to clear the incoming labels. The moving lens samples
            // these colours underneath, while the labels stay above it.
            let dot = center + parent.world_offset(Vec2::X * (j as f32 - 1.) * 12.);
            let fan = smooth((progress - 0.02 * j as f32) / 0.61);
            let dest = at(-129.);
            let bullet = Vec2::new(
                dot.x + (dest.x - dot.x) * fan,
                dot.y + (dest.y - dot.y) * lift,
            );
            let radius = 3.3 + (12. * unit - 3.3) * fan;
            let color = Ink(swatch(color, fan), morph);
            if slide > 0.001 {
                ink.dot(bullet.x, bullet.y, radius, color);
            } else {
                f.underlay.dot(bullet.x, bullet.y, radius, color);
            }
            if alpha > 0.001 {
                let active = self.backdrop == j as u32;
                let label = if active { Ink(MINT.0, alpha) } else { white };
                ink.morph_text(
                    name,
                    at(-101.).into(),
                    18.,
                    label,
                    unit,
                    pose.bend,
                    pose.softness,
                );
                if active {
                    let tick = at(128.);
                    icon(ink, "tick", tick.x, tick.y, 23. * unit, label);
                }
            }
            if self.active == 2 && self.menu.open() && alpha > 0.64 {
                // Adjacent rows share a boundary. Crossing the visual gutter
                // must not briefly dismiss the lens or toggle the whole menu.
                let target = Rect::centered(row.center(), Vec2::new(row.width, ROW_PITCH * unit));
                self.targets.push((target, Hit::Paper(j as u32)));
            }
        }

        // The highlight is an actual second refraction of the frosted menu.
        // Paint labels after that pass so moving across text never magnifies it.
        let marker = motion.control().marker();
        let focus = marker.position().clamp(-0.09, 2.09);
        let lo = (focus as usize).min(1);
        let t = focus - lo as f32;
        let a = poses[lo + 1].opacity;
        let b = poses[lo + 2].opacity;
        let opacity = ((a + (b - a) * t) * morph * marker.strength() * (1. - slide)).clamp(0., 1.);
        if opacity <= 0.002 {
            return;
        }
        let (first, next) = (rows[lo], rows[lo + 1]);
        let at = first.center().lerp(next.center(), t);
        let unit = (first.height + (next.height - first.height) * t) / ROW_SIZE.y;
        let field = marker.lens(at, ROW_SIZE, unit, opacity);
        if self.layered && slide <= 0.001 {
            f.accents.add(field);
        } else {
            let rect = field.rect;
            let corner = (25. * unit).min(rect.height * 0.5);
            // While the switch is morphing, the parent already occupies the
            // accent plane. Avoid trying to refract it within its own pass.
            if slide > 0.001 {
                ink.fill(rect, corner, Ink(0x99efff, 0.074 * opacity));
            } else {
                f.underlay
                    .fill(rect, corner, Ink(0x99efff, 0.074 * opacity));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pad::Action;

    fn ready() -> Lab {
        let mut lab = Lab::new((1600, 900));
        lab.activate(Hit::Hide);
        lab.activate(Hit::Tab(2));
        for _ in 0..180 {
            lab.update(1. / 60.);
        }
        assert!(!lab.update(1. / 60.));
        lab.draw("DX12");
        lab
    }

    fn row(lab: &Lab, id: u32) -> Vec2 {
        lab.targets
            .iter()
            .find(|(_, hit)| *hit == Hit::Paper(id))
            .unwrap()
            .0
            .center()
    }

    fn marker(lab: &mut Lab) -> Rect {
        lab.draw("DX12").accents.layers()[0].parts[0].rect
    }

    #[test]
    fn reduced_motion_after_resize_settles_the_menu_and_its_ink_together() {
        let mut lab = ready();
        for open in [false, true] {
            lab.activate(Hit::Menu);
            assert_eq!(lab.menu.open(), open);
            for _ in 0..12 {
                lab.update(1. / 120.);
            }
            let poses = |lab: &Lab| lab.menu_motion.children.sample(&lab.menu, -ANCHOR);
            let before = poses(&lab);
            assert!(before.iter().any(|p| p.bend != 0. && p.softness > 0.));
            let shape = lab.menu_shape();
            lab.resize(if open { (1290, 900) } else { (1920, 1080) });
            assert_eq!(poses(&lab), before);
            assert_eq!(lab.menu_shape(), shape);

            lab.menu.settle();
            lab.menu_motion.ui.settle(Hit::Menu);
            assert!(
                !lab.menu_motion
                    .children
                    .sync(SLOTS, 0., &lab.menu, Vec2::ZERO, true)
            );
            assert!(!lab.advance_menu(1. / 120., 0., Vec2::ZERO));
            for pose in poses(&lab) {
                assert_eq!(pose.bend, 0.);
                assert_eq!(pose.softness, 0.);
                assert_eq!(pose.offset, Vec2::ZERO);
                assert_eq!(pose.opacity, if open { 1. } else { 0. });
            }
            lab.draw("DX12");
            let rows = lab
                .targets
                .iter()
                .filter(|(_, h)| matches!(h, Hit::Paper(_)))
                .count();
            assert_eq!(rows, if open { ITEMS.len() } else { 0 });
        }
    }

    #[test]
    #[ignore = "requires a graphics adapter and Windows fonts"]
    fn moving_and_dismissing_the_lens_never_transfers_the_label_tint() -> std::io::Result<()> {
        use glass_lab::view::{self, Capture, Gpu, Studio};
        let gpu = Gpu::new(&view::instance(), None)?;
        let mut stage = Studio::new(&gpu.device, view::RGBA);
        let mut lab = ready();
        let out = Capture::new(&gpu, lab.layout.size);
        let last = row(&lab, 2);
        let first = row(&lab, 0);
        lab.move_to(last);
        lab.update(0.4);
        lab.move_to(first);
        for (ticks, leave) in [(4, false), (6, false), (40, false), (4, true), (60, false)] {
            if leave {
                lab.pointer_left();
            }
            for _ in 0..ticks {
                lab.update(1. / 120.);
            }
            stage.draw(&gpu, out.target(), &lab.draw("GPU"));
            let pixels = out.read(&gpu)?;
            // Count fully covered glyph pixels, excluding swatches and checkmarks.
            for index in 0..ITEMS.len() as u32 {
                let center = row(&lab, index);
                let scale = lab.layout.scale;
                let mut mint = 0;
                let mut white = 0;
                for y in ((center.y - 12.) * scale) as u32..((center.y + 12.) * scale) as u32 {
                    for x in ((center.x - 101.) * scale) as u32..((center.x + 88.) * scale) as u32 {
                        let [r, g, b, _] = pixels[(x, y)].0;
                        let near = |rgb: u32| {
                            let [_, red, green, blue] = rgb.to_be_bytes();
                            r.abs_diff(red) <= 5 && g.abs_diff(green) <= 5 && b.abs_diff(blue) <= 5
                        };
                        mint += usize::from(near(MINT.0));
                        white += usize::from(near(0xffffff));
                    }
                }
                if index == lab.backdrop {
                    assert!(
                        mint > 10 && white == 0,
                        "active {index} mint={mint}, white={white}"
                    );
                } else {
                    assert!(
                        white > 10 && mint == 0,
                        "inactive {index} mint={mint}, white={white}"
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn cursor_keys_and_reversal_share_one_moving_marker() {
        let mut lab = ready();
        let (first, last) = (row(&lab, 0), row(&lab, 2));
        assert!(lab.draw("DX12").accents.is_empty());
        lab.move_to(first);
        lab.update(0.4);
        lab.update(0.4);
        assert_eq!(marker(&mut lab).center(), first);
        lab.move_to(last);
        lab.update(0.06);
        let halfway = marker(&mut lab);
        assert!(halfway.center().y > first.y && halfway.center().y < last.y);
        assert!(halfway.height > 54.);
        lab.command(Action::Up);
        assert_eq!(marker(&mut lab), halfway);
        assert_eq!(lab.selected_paper, Some(1));
        lab.update(0.4);
        assert!(marker(&mut lab).center().distance(row(&lab, 1)) < 0.1);
        lab.command(Action::Confirm);
        assert_eq!(lab.backdrop, 1);
        assert!(!lab.menu.open());
        assert_ne!(lab.hit(last), Some(Hit::Paper(2)));
    }

    #[test]
    fn a_photo_has_no_swatch_but_can_be_replaced_by_the_last_row() {
        let mut lab = ready();
        lab.photo = true;
        lab.backdrop = 3;
        lab.command(Action::Down);
        assert_eq!(lab.selected_paper, Some(0));
        lab.command(Action::Up);
        assert_eq!(lab.selected_paper, Some(2));
        assert_eq!(lab.backdrop, 3);
        lab.command(Action::Confirm);
        assert_eq!(lab.backdrop, 2);
        assert!(!lab.menu.open());
    }

    #[test]
    fn a_pointer_pick_commits_without_waiting_for_a_frame() {
        let mut lab = ready();
        lab.move_to(row(&lab, 1));
        lab.press();
        lab.release();
        assert_eq!(lab.backdrop, 1);
        assert_eq!(lab.menu_motion.control().value(), 1);
        assert!(!lab.menu.open());
        assert!(lab.selected_paper.is_none());
    }

    #[test]
    fn hover_opens_at_the_pointer_and_recedes_in_place_without_selecting() {
        let mut lab = ready();
        let last = row(&lab, 2);
        assert!(lab.pointer_moved(last));
        lab.update(0.036);
        let entering = marker(&mut lab);
        assert!(entering.center().distance(last) < 0.01);
        assert!(entering.height < ROW_SIZE.y && entering.width < ROW_SIZE.x);
        lab.update(0.4);
        let shown = marker(&mut lab);
        assert!(shown.height > entering.height);
        assert!(lab.pointer_moved(last + Vec2::X * WIDTH));
        lab.update(0.045);
        let leaving = marker(&mut lab);
        assert!(leaving.center().distance(last) < 0.01);
        assert!(leaving.height < shown.height && leaving.width < shown.width);
        lab.update(0.3);
        assert!(lab.draw("DX12").accents.is_empty());
        assert_eq!(lab.backdrop, 0);
        let second = row(&lab, 1);
        lab.pointer_moved(second);
        lab.update(0.04);
        assert!(marker(&mut lab).center().distance(second) < 0.01);
        assert!(lab.pointer_left());
        lab.update(0.4);
        assert!(lab.draw("DX12").accents.is_empty());
        assert!(!lab.pointer_left());
        // Wait for the slower scene-wide light spring and the subpixel
        // tail of the fade to settle before checking that redraws stop.
        for _ in 0..90 {
            lab.update(1. / 60.);
        }
        assert_eq!(lab.menu_motion.control().marker().strength(), 0.);
        assert!(!lab.update(1. / 60.));
    }

    #[test]
    fn crossing_gutters_keeps_the_lens_and_pointer_motion_ends_key_focus() {
        let mut lab = ready();
        let (first, last) = (row(&lab, 0), row(&lab, 2));
        for i in 0..=126 {
            let p = first.lerp(last, i as f32 / 126.);
            assert!(matches!(lab.hit(p), Some(Hit::Paper(_))));
            lab.pointer_moved(p);
            lab.update(1. / 120.);
            assert!(lab.menu_motion.control().marker().shown());
        }
        lab.pad_command(Action::Up);
        lab.update(0.4);
        assert_eq!(lab.selected_paper, Some(1));
        assert!(marker(&mut lab).center().distance(row(&lab, 1)) < 0.1);
        assert!(lab.pointer_moved(Vec2::ZERO));
        lab.update(0.4);
        assert!(lab.selected_paper.is_none());
        assert!(lab.draw("DX12").accents.is_empty());
    }

    #[test]
    fn a_moving_menu_rechecks_hover_without_an_extra_mouse_event() {
        let mut lab = ready();
        let cursor = row(&lab, 2);
        lab.pointer_moved(cursor);
        lab.update(0.3);
        lab.move_menu(lab.position() + Vec2::X * 260.);
        for _ in 0..80 {
            lab.update(1. / 60.);
            lab.draw("DX12");
        }
        assert_eq!(lab.cursor, cursor);
        assert!(lab.menu_motion.hovered.is_none());
        assert!(lab.draw("DX12").accents.is_empty());
    }

    #[test]
    fn moving_rows_stay_inside_the_menu_and_follow_the_title() {
        let mut lab = ready();
        let header = lab.position() - Vec2::new(0., 100.);
        lab.move_to(header);
        lab.press();
        lab.move_to(header + Vec2::new(235., -120.));
        for i in 0..96 {
            if i == 10 {
                lab.move_to(header - Vec2::new(175., -100.));
            }
            if i == 20 {
                lab.release();
                lab.activate(Hit::Menu);
            }
            if i == 29 {
                lab.activate(Hit::Menu);
            }
            lab.update(1. / 120.);
            let frame = lab.draw("DX12");
            let surface = frame.scene.layers()[0].parts[0];
            for &(r, hit) in &lab.targets {
                if matches!(hit, Hit::Paper(_)) {
                    assert_eq!(lab.hit(r.center()), Some(hit));
                    for x in [-0.46, 0.46] {
                        assert!(surface.contains(r.center() + Vec2::X * x * r.width));
                    }
                }
            }
        }
        assert_eq!(lab.hit(row(&lab, 2)), Some(Hit::Paper(2)));
        assert!(lab.menu_motion.hovered.is_none());
    }

    #[test]
    fn flat_selection_and_frozen_focus_keep_the_same_targets() {
        let mut lab = ready();
        lab.command(Action::Down);
        lab.update(0.03);
        lab.command(Action::Freeze);
        let before = marker(&mut lab);
        let second = row(&lab, 1);
        lab.move_to(row(&lab, 2));
        assert!(!lab.update(0.24));
        assert_eq!(marker(&mut lab), before);
        lab.command(Action::ToggleLayers);
        assert!(lab.draw("DX12").accents.is_empty());
        assert_eq!(lab.hit(second), Some(Hit::Paper(1)));
        lab.command(Action::ToggleLayers);
        assert_eq!(marker(&mut lab), before);
        lab.command(Action::Step);
        assert_ne!(marker(&mut lab), before);
    }
}

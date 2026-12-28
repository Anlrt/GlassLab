//! An anchored button, its expanding panel and a transient focus lens.
use super::{
    draw::{MINT, box_at, icon},
    model::{Hit, Lab},
};
use glass_lab::{
    Morph, MotionGroup,
    optics::{Animated, Color, Glass, Material, Rect, Shape, Spring, Vec2},
    view::{Drawing, Ink},
};

const WIDTH: f32 = 366.;
const HEIGHT: f32 = 292.;
const ROW_PITCH: f32 = 63.;
const ROW_SIZE: Vec2 = Vec2::new(318., 54.);
const ANCHOR: Vec2 = Vec2::new(0., 100.);
const ITEMS: [(&str, u32); 3] = [
    ("Аврора", 0x83ddff),
    ("Закат", 0xff9b82),
    ("Координатная сетка", 0x7b88ae),
];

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
    children: MotionGroup<4>,
    marker: Animated,
    strength: Animated,
    pub hovered: Option<u32>,
}

impl Default for MenuMotion {
    fn default() -> Self {
        Self {
            children: MotionGroup::default(),
            marker: Animated::new(0., Spring::SNAPPY),
            strength: Animated::new(0., Spring::SNAPPY),
            hovered: None,
        }
    }
}

impl Lab {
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
        if open && let Some(row) = row {
            if motion.strength.value <= 0.002 {
                motion.marker.snap(row as f32);
            }
            motion
                .marker
                .animate_to(row as f32, Spring::new(0.31, 0.25));
            motion.strength.animate_to(1., Spring::new(0.27, 0.4));
        } else if motion.strength.target != 0. {
            // Brake a moving lens where the pointer left it. Preserve its
            // velocity for the first few frames of the closing animation.
            motion
                .marker
                .animate_to(motion.marker.value, Spring::new(0.10, 0.));
            motion.strength.animate_to(0., Spring::new(0.19, 0.));
        }
        let v = if self.active == 2 {
            velocity
        } else {
            Vec2::ZERO
        };
        motion.marker.step(dt)
            | motion.strength.step(dt)
            | motion.children.advance(dt, &self.menu, v)
    }

    pub fn draw_menu(&mut self, f: &mut Drawing, parent: &Glass, morph: f32, slide: f32) {
        let motion = &self.menu_motion;
        let poses = motion.children.sample(&self.menu, -ANCHOR);
        let body = parent.rect;
        let center = body.center();
        let fit = (body.width / WIDTH).min(body.height / HEIGHT);
        let ink = &mut f.ink;
        let progress = self.menu.progress();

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
            let (name, color) = ITEMS[j];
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
                dot.y + (dest.y - dot.y) * smooth(progress / 0.78),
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
        let focus = motion.marker.value.clamp(-0.09, 2.09);
        let lo = (focus as usize).min(1);
        let t = focus - lo as f32;
        let a = poses[lo + 1].opacity;
        let b = poses[lo + 2].opacity;
        let opacity =
            ((a + (b - a) * t) * morph * motion.strength.value * (1. - slide)).clamp(0., 1.);
        if opacity <= 0.002 {
            return;
        }
        let (first, next) = (rows[lo], rows[lo + 1]);
        let at = first.center().lerp(next.center(), t);
        let unit = (first.height + (next.height - first.height) * t) / ROW_SIZE.y;
        let speed = (motion.marker.velocity / 12.).clamp(-1., 1.);
        let stretch = speed.abs();
        let reveal = motion.strength.value;
        let scale = Vec2::new(0.83 + 0.17 * reveal, 0.52 + 0.48 * reveal);
        let rect = Rect::centered(
            at,
            (ROW_SIZE + Vec2::new(-15., 21.) * stretch) * scale * unit,
        );
        let corner = (25. * unit).min(rect.height * 0.5);
        if self.layered && slide <= 0.001 {
            let mut m = Material::clear();
            m.shadow.opacity = 0.16 * opacity;
            m.shadow.offset_y = 2.;
            m.shadow.blur = 7.;
            m.depth = 16. * unit * opacity;
            m.refraction = 0.76 * opacity;
            m.specular = 0.58 * opacity;
            m.dispersion = 0.24 * opacity;
            m.tint = Some(Color::hex(0x99efff).with_alpha(0.074 * opacity));
            let field = Glass::new(rect)
                .shape(Shape::Rounded(corner))
                .flow(Vec2::Y * (0.048 * speed))
                .material(m);
            f.accents.add(field);
        } else {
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
        assert_eq!(lab.menu_motion.strength.value, 0.);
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
            assert_eq!(lab.menu_motion.strength.target, 1.);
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

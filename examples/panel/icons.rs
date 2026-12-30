//! Monochrome symbols in a centred 24-point coordinate system.
use glass_lab::{
    optics::{Rect, Vec2},
    view::{Canvas, Ink},
};
use std::f32::consts::{FRAC_PI_4, PI, TAU};

#[derive(Clone, Copy)]
pub(super) enum Icon {
    Wifi,
    Bluetooth,
    Broadcast,
    Moon,
    Palette,
    Sun,
    Speaker,
    Mute,
    Play,
    Pause,
    Next,
    Previous,
    Wallpaper,
    Control,
    Glass,
}

pub(super) fn draw(c: &mut Canvas, icon: Icon, center: Vec2, size: f32, ink: Ink) {
    if size <= 0. || ink.1 <= 0. {
        return;
    }
    let s = size / 24.;
    let at = |x, y| center + Vec2::new(x, y) * s;
    let rect = |x, y, w, h| Rect::centered(at(x, y), Vec2::new(w, h) * s);
    let dot = |c: &mut Canvas, x, y, radius: f32| {
        let p = at(x, y);
        c.dot(p.x, p.y, radius * s, ink);
    };
    let path = |c: &mut Canvas, width: f32, points: &[[f32; 2]]| {
        for pair in points.windows(2) {
            let [x, y] = pair[0];
            let [u, v] = pair[1];
            c.line(at(x, y).to_array(), at(u, v).to_array(), width * s, ink);
        }
    };
    let arc = |c: &mut Canvas, origin: [f32; 2], r: f32, start: f32, end: f32, width: f32| {
        let steps = ((end - start).abs() * r.sqrt() * 1.6).ceil() as usize;
        let p = at(origin[0], origin[1]);
        let mut a = Vec2::from_angle(start);
        let turn = Vec2::from_angle((end - start) / steps as f32);
        for _ in 0..steps {
            let b = turn.rotate(a);
            c.line(
                (p + a * (r * s)).to_array(),
                (p + b * (r * s)).to_array(),
                width * s,
                ink,
            );
            a = b;
        }
    };
    // Two nested round-joined paths keep all three sides straight at any DPI.
    let play = |c: &mut Canvas, x: f32, scale: f32| {
        for extent in [1., 0.5] {
            let a = x - 5.2 * extent * scale;
            let b = x + 10.4 * extent * scale;
            let h = 9. * extent * scale;
            path(c, 3.7 * scale.abs(), &[[a, -h], [b, 0.], [a, h], [a, -h]]);
        }
        dot(c, x, 0., 1.55 * scale.abs());
    };
    match icon {
        Icon::Wifi => {
            for r in [8.6, 14.8] {
                arc(c, [0., 8.], r, -2.35, -0.79, 3.35);
            }
            dot(c, 0., 6.35, 2.45);
        }
        Icon::Bluetooth => path(
            c,
            2.1,
            &[
                [-6.6, -5.3],
                [6.4, 5.8],
                [0., 10.9],
                [0., -10.9],
                [6.4, -5.8],
                [-6.6, 5.3],
            ],
        ),
        Icon::Broadcast => {
            for radius in [4.5, 7.8, 11.1] {
                arc(c, [0., 0.6], radius, 2.07, TAU + 1.07, 1.65);
            }
            dot(c, 0., 0.6, 1.9);
        }
        Icon::Moon => {
            // Discs tangent to both arcs leave the opening fully transparent.
            let (r, offset) = (11_f32, 7.5_f32);
            let tip = (offset / (2. * r)).acos();
            for step in 0..=32 {
                // Concentrate samples where the crescent tapers to its tips.
                let angle = PI - (PI - tip - 0.085) * (PI * step as f32 / 32.).cos();
                let h = offset * angle.cos();
                let radius = (offset * offset - 2. * r * h) / (4. * r - 2. * h);
                let p = Vec2::from_angle(angle - FRAC_PI_4) * (r - radius);
                dot(c, p.x + 0.6, p.y - 0.6, radius);
            }
        }
        Icon::Palette => {
            arc(c, [0., 0.], 10.5, 1.62, TAU + 0.055, 2.);
            arc(c, [9., 0.5], 1.5, 0., PI * 0.5, 2.);
            path(c, 2., &[[9., 2.], [6.2, 2.]]);
            arc(c, [6.2, 5.2], 3.2, -PI * 0.5, -PI * 1.08, 2.);
            arc(c, [-0.5, 6.8], 3.7, -0.24, PI * 0.5, 2.);
            for [x, y] in [[-5.8, 2.7], [-5.8, -3.], [-1., -6.4], [4.9, -4.5]] {
                dot(c, x, y, 1.55);
            }
        }
        Icon::Sun => {
            dot(c, 0., 0., 5.55);
            for i in 0..8 {
                let dir = Vec2::from_angle(i as f32 * FRAC_PI_4);
                path(c, 1.85, &[(dir * 8.65).to_array(), (dir * 11.).to_array()]);
            }
        }
        Icon::Speaker | Icon::Mute => {
            c.fill(rect(-8., 0., 7., 8.), 1.5 * s, ink);
            for i in 0..5 {
                let x = -6.1 + i as f32 * 1.25;
                let h = 2.8 + i as f32 * 1.05;
                path(c, 2.6, &[[x, -h], [x, h]]);
            }
            if matches!(icon, Icon::Speaker) {
                for r in [4.1, 8.1, 12.1] {
                    arc(c, [-1., 0.], r, -0.68, 0.68, 1.85);
                }
            } else {
                path(c, 2.1, &[[4., -3.4], [10.8, 3.4]]);
                path(c, 2.1, &[[4., 3.4], [10.8, -3.4]]);
            }
        }
        Icon::Play => play(c, -1.7, 1.),
        Icon::Pause => {
            for x in [-4.7, 4.7] {
                c.fill(rect(x, 0., 5.7, 19.8), 1.5 * s, ink);
            }
        }
        Icon::Next | Icon::Previous => {
            let sign = if matches!(icon, Icon::Next) { 1. } else { -1. };
            for x in [-7.3, 4.1] {
                play(c, x * sign, 0.64 * sign);
            }
        }
        Icon::Wallpaper => {
            c.outline(rect(0., 0., 23., 18.5), 3.7 * s, 2. * s, ink);
            dot(c, -5.2, -3.4, 1.95);
            path(
                c,
                2.,
                &[
                    [-10., 5.],
                    [-5.4, 0.9],
                    [-2.4, 3.4],
                    [4.1, -3.2],
                    [10., 2.5],
                ],
            );
        }
        Icon::Control => {
            for sign in [-1., 1.] {
                c.outline(rect(0., 5.45 * sign, 23., 9.3), 4.65 * s, 1.95 * s, ink);
                dot(c, 6.85 * sign, 5.45 * sign, 1.86);
            }
        }
        Icon::Glass => {
            c.outline(rect(0., 0., 22., 22.), 11. * s, 1.9 * s, ink);
            arc(c, [0., 0.], 6.8, PI + 0.2, PI + 1.3, 1.9);
            arc(c, [0., 0.], 6.8, 0.18, 0.68, 1.9);
        }
    }
}

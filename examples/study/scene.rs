//! All distances in the design are logical points. The backplane contains
//! only ink. Only the spectrum slider can cross another sheet of glass.
use super::*;
use glass_lab::optics::Corner;

const GUIDES: [Vec2; 2] = [Vec2::new(285.5, 173.), Vec2::new(1191., 548.)];
const RADIUS: f32 = 140.;
const GAP: f32 = 20.;

const COLOURS: &[(f32, u32)] = &[
    (1077., 0x24b8e4),
    (1107., 0x27a2df),
    (1165., 0x336bc4),
    (1217., 0x41469f),
    (1251., 0x5c3c9c),
    (1308., 0xb936a6),
    (1348., 0xe835ac),
    (1390., 0xe93492),
    (1447., 0xe93672),
    (1504., 0xec364a),
    (1533., 0xf14345),
    (1584., 0xf7844b),
    (1624., 0xf7ba43),
    (1664., 0xf5db42),
    (1706., 0xebea4d),
    (1736., 0xc3e84f),
    (1766., 0x88db57),
    (1795., 0x51c75f),
];

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let channel = |s: u32| {
        let v = ((a >> s) & 255) as f32;
        (v + (((b >> s) & 255) as f32 - v) * t).round() as u32
    };
    (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

// Exactly one column per physical pixel, even at a fractional window scale.
fn spectrum(c: &mut Canvas, scale: f32, offset: f32) {
    let mut i = 1;
    let left = ((1077. + offset) * scale).floor() as i32;
    let right = ((1795. + offset) * scale).ceil() as i32;
    for column in left..right {
        let x = (column as f32 + 0.5) / scale - offset;
        let dx = (x - 1436.).abs() - 313.;
        let height = (46_f32.powi(2) - dx.max(0.).powi(2)).max(0.).sqrt();
        while i < COLOURS.len() - 1 && x > COLOURS[i].0 {
            i += 1;
        }
        let (x0, a) = COLOURS[i - 1];
        let (x1, b) = COLOURS[i];
        let color = mix(a, b, ((x - x0) / (x1 - x0)).clamp(0., 1.));
        c.fill(
            Rect::new(x - 0.5 / scale, 249. - height, 1. / scale, 2. * height),
            0.,
            Ink(color, 1.),
        );
    }
}

fn guides(c: &mut Canvas, p: [Vec2; 5]) {
    let faint = Ink(0x243554, 0.16);
    let mid = Ink(0x263855, 0.26);
    let line = |c: &mut Canvas, a: [f32; 2], b: [f32; 2]| c.line(a, b, 0.46, faint);
    let circle = |c: &mut Canvas, xy: Vec2, r: f32| {
        c.outline(Rect::centered(xy, Vec2::splat(2. * r)), r, 0.42, mid)
    };
    for a in GUIDES {
        let x = a.x;
        for r in [62.5, RADIUS] {
            circle(c, a, r);
        }
        let start = if x < 500. { 175. } else { 123. };
        let end = if x < 500. { 135. } else { 198. };
        line(c, (a - start).to_array(), (a + end).to_array());
    }
    let bead = p[BEAD];
    for (a, b) in [
        ([468., 186.], [870., 186.]),
        ([883., 138.], [bead.x + 125., 138.]),
        ([bead.x, bead.y - 96.], [bead.x, bead.y + 104.]),
        ([0., 486.], [799., 486.]),
        ([970., 249.], [1871., 249.]),
        ([706., 388.5], [1066., 388.5]),
        ([896.5, 239.], [896.5, 532.]),
    ] {
        line(c, a, b);
    }
    for (xy, r) in [
        (Vec2::new(572.5, 186.), 75.5),
        (p[TOGGLE] + Vec2::X * 47., 49.),
        (p[TOGGLE] + Vec2::X * 50., 124.),
        (Vec2::new(1016.5, 138.), 61.),
        (Vec2::new(1011., 138.), 112.),
        (bead, 61.),
        (p[HUE], 124.),
        (p[BLUE] - Vec2::X * 44., 65.),
        (p[BLUE] + Vec2::X * 44., 65.),
        (p[PLUS], 63.),
    ] {
        circle(c, xy, r);
    }
}

// Tune both profiles in points. Keep the same input for both renderer modes.
fn crystal(
    (depth, width): (f32, f32),
    (return_depth, return_width): (f32, f32),
    (offset, blur, opacity): (f32, f32, f32),
) -> Material {
    let mut m = Material::clear().refractions(
        Refraction::new(depth, width),
        Refraction::new(return_depth, return_width),
    );
    m.refraction = 0.92;
    m.dispersion = 0.085;
    m.specular = 1.;
    m.finish.key = 1.85;
    m.finish.fill = 2.;
    m.shadow.blur = blur;
    m.shadow.opacity = opacity;
    m.shadow.offset_y = offset;
    m
}

pub(super) fn draw(
    frame: &mut Composition,
    state: &motion::State,
    scale: f32,
    origin: Vec2,
    show: bool,
) {
    let p = state.positions();
    let mut root = frame.root();
    root.group(origin, |ui| {
        ui.content(|c| {
            c.fill(
                Rect::new(
                    -origin.x - 1.,
                    -origin.y - 1.,
                    1904. + origin.x * 2.,
                    734. + origin.y * 2.,
                ),
                0.,
                Ink(0xd3d6de, 1.),
            );
            // The fills extend beyond the reference cut so the design also works fullscreen.
            let start = -origin.x - 48.;
            c.fill(
                Rect::new(start, 461., 753. - start, 50.),
                25.,
                Ink(0xc7cbd3, 1.),
            );
            c.fill(
                Rect::new(start, 461., p[BLUE].x + 21. - start, 50.),
                25.,
                Ink(0x3a7fd7, 1.),
            );
            let amount = ((p[TOGGLE].x - 615.) / 65.).clamp(0., 1.);
            c.fill(
                TOGGLE_RAIL,
                TOGGLE_RAIL.height * 0.5,
                Ink(mix(0xb9c0cb, 0x59bb5e, amount), 1.),
            );
            spectrum(c, scale, origin.x);
        });
        let large = crystal((4., 8.), (196., 6.), (104., 36., 0.066));
        let end = GUIDES[0] + RADIUS;
        let start = GUIDES[1] - RADIUS;
        let corners = [
            Rect::new(
                -700. - origin.x,
                -600. - origin.y,
                end.x + 700. + origin.x,
                end.y + 600. + origin.y,
            ),
            Rect::new(start.x, start.y, 610., 850. + origin.y),
        ];
        for r in corners {
            ui.glass(
                Glass::new(r)
                    .shape(Shape::Rounded(RADIUS))
                    .outset(GAP, Corner::Continuous)
                    .material(large),
            );
        }
        let mut pair = crystal((3., 7.6), (35., 16.), (61., 27., 0.117));
        pair.finish.key = 1.65;
        pair.finish.fill = 0.92;
        let body = Glass::new(Rect::new(933., 54., 305., 168.)).material(pair);
        ui.fuse(72., 0, [body, state.glass(BEAD).material(pair)]);
        let mut toggle = crystal((69., 10.), (7., 72.), (35., 33., 0.230));
        toggle.dim = 0.007;
        let mut rail = crystal((92., 17.5), (2., 4.), (69., 30., 0.117));
        rail.dim = 0.017;
        rail.dispersion = 0.038;
        for (id, m) in [
            (TOGGLE, toggle),
            (BLUE, rail),
            (PLUS, crystal((76., 8.), (0., 0.), (62., 28., 0.118))),
        ] {
            ui.glass(state.glass(id).material(m));
        }
        // The mobile lens must refract the bridge when they overlap.
        ui.overlay(|top| {
            let hue = crystal((83., 14.5), (0., 0.), (46., 26., 0.139));
            top.glass(state.glass(HUE).material(hue));
        });
        ui.content(|c| {
            if show {
                guides(c, p);
            }
            let angle = state.turn.value * std::f32::consts::FRAC_PI_4;
            let unit = Vec2::from_angle(angle);
            for i in 1..=12 {
                for axis in [unit, unit.perp()] {
                    let v = axis * 33.5;
                    let center = p[PLUS] + Vec2::new(0., 2.);
                    c.line(
                        (center - v).to_array(),
                        (center + v).to_array(),
                        8. + i as f32 * 1.6,
                        Ink(0x171c32, 0.009),
                    );
                }
            }
            for axis in [unit, unit.perp()] {
                let v = axis * 33.5;
                c.line(
                    (p[PLUS] - v).to_array(),
                    (p[PLUS] + v).to_array(),
                    8.,
                    Ink(0x020204, 1.),
                );
            }
        });
    });
}

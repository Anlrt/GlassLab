//! Public transition API with no drawing feature, window or device.
use glass_lab::{
    ContentMotion, Morph, MotionGroup, Transition, TransitionProfile,
    fluid::substeps,
    optics::{Rect, Vec2},
};

const BUTTON: Rect = Rect::new(230., 290., 82., 82.);
const PANEL: Rect = Rect::new(120., 85., 366., 292.);

#[derive(Default)]
struct Menu {
    body: Transition,
    rows: MotionGroup<4>,
}

impl Menu {
    fn step(&mut self, dt: f32, velocity: Vec2) -> bool {
        self.body.advance(dt) | self.rows.advance(dt, &self.body, velocity)
    }

    fn pose(&self) -> (Morph, [ContentMotion; 4]) {
        (
            self.body.morph(BUTTON, PANEL, 41., 40.),
            self.rows
                .sample(&self.body, PANEL.center() - BUTTON.center()),
        )
    }
}

#[test]
fn reverse_without_teleporting_the_outline_or_its_contents() {
    let mut menu = Menu::default();
    menu.body.set(true);
    menu.step(0.10, Vec2::ZERO);
    let before = menu.pose();
    assert!(before.0.flow.length() > 0.01);
    menu.body.set(false);
    assert_eq!(menu.pose(), before);
    for dt in [0., -0.1, f32::NAN, f32::INFINITY] {
        menu.step(dt, Vec2::ZERO);
        assert_eq!(menu.pose(), before);
    }
    menu.step(1. / 240., Vec2::ZERO);
    let (outline, rows) = menu.pose();
    assert!(outline.rect.height > before.0.rect.height);
    assert!(rows[0].opacity > before.1[0].opacity);
    menu.step(0.06, Vec2::ZERO);
    let closing = menu.pose();
    menu.body.set(true);
    assert_eq!(menu.pose(), closing);
    menu.step(1. / 240., Vec2::ZERO);
    assert!(menu.pose().0.rect.height < closing.0.rect.height);
}

#[test]
fn unequal_durations_cannot_launch_the_surface_past_its_bounds() {
    for opening in [true, false] {
        let mut menu = Menu::default();
        menu.body.set_profile(TransitionProfile {
            open_seconds: if opening { 0.1 } else { 2. },
            close_seconds: if opening { 2. } else { 0.1 },
            ..Default::default()
        });
        menu.body.set(!opening);
        menu.step(12., Vec2::ZERO);
        menu.body.set(opening);
        menu.step(0.016, Vec2::ZERO);
        let before = menu.pose();
        menu.body.set(!opening);
        assert_eq!(menu.pose(), before);
        for _ in 0..240 {
            menu.step(1. / 120., Vec2::ZERO);
            let (outline, _) = menu.pose();
            let r = outline.rect;
            assert!((0.65 * BUTTON.width..=1.15 * PANEL.width).contains(&r.width));
            assert!((0.65 * BUTTON.height..=1.15 * PANEL.height).contains(&r.height));
            assert!((0.0..=r.width.min(r.height) * 0.5).contains(&outline.radius));
        }
    }
}

#[test]
fn staggered_rows_regain_sharpness_and_stop_requesting_redraws() {
    let mut menu = Menu::default();
    menu.body.set(true);
    menu.step(0.12, Vec2::ZERO);
    let (_, rows) = menu.pose();
    assert!(
        rows.windows(2)
            .all(|pair| pair[0].opacity > pair[1].opacity)
    );
    assert!(rows.iter().all(|row| row.softness > 0. && row.bend > 0.));
    for (open, bounds, opacity) in [(true, PANEL, 1.), (false, BUTTON, 0.)] {
        menu.body.set(open);
        for _ in 0..240 {
            menu.step(1. / 120., Vec2::ZERO);
        }
        assert!(!menu.step(1. / 120., Vec2::ZERO));
        let (outline, rows) = menu.pose();
        assert_eq!(outline.rect, bounds);
        assert_eq!(outline.flow, Vec2::ZERO);
        for row in rows {
            assert_eq!(row.opacity, opacity);
            assert_eq!(row.offset, Vec2::ZERO);
            assert_eq!((row.softness, row.bend), (0., 0.));
            if open {
                assert_eq!(row.scale, 1.);
            }
        }
    }
}

#[test]
fn drag_lags_behind_the_anchor_and_relaxes_after_release() {
    let mut menu = Menu::default();
    menu.body.set(true);
    menu.step(3., Vec2::ZERO);
    let velocity = Vec2::new(650., -260.);
    menu.step(0.14, velocity);
    let (outline, rows) = menu.pose();
    assert_eq!(outline.rect, PANEL);
    assert!(rows[0].offset.dot(velocity) < 0.);
    assert!(rows[3].offset.length() > rows[0].offset.length());
    assert!(menu.step(1. / 120., Vec2::ZERO));
    assert_ne!(menu.pose().1[0].offset, Vec2::ZERO);
    assert!(!menu.step(1., Vec2::ZERO));
    assert_eq!(menu.pose().1[3].offset, Vec2::ZERO);
}

#[test]
fn attachment_points_round_trip_through_shear_and_stretch() {
    let mut menu = Menu::default();
    menu.body.set(true);
    menu.step(0.13, Vec2::new(-560., 170.));
    let (outline, rows) = menu.pose();
    let surface = outline.glass().deform(Vec2::new(0.075, -0.13));
    for local in [Vec2::ZERO, Vec2::new(41., 33.), Vec2::new(-58., -52.)] {
        for row in rows {
            let at = row.position(&surface, local);
            assert!(surface.contains(at));
            let hit = surface.local_offset(at - surface.rect.center());
            assert!(hit.distance(local * row.scale + row.offset) < 0.0001);
        }
    }
}

#[test]
fn equal_time_samples_agree_across_frame_boundaries() {
    let run = |dt: f32| {
        let mut menu = Menu::default();
        [(true, 0.10, 880.), (false, 0.08, -560.), (true, 0.15, 0.)].map(
            |(open, mut remaining, speed)| {
                menu.body.set(open);
                while remaining > 0. {
                    let frame = dt.min(remaining);
                    for h in substeps(frame) {
                        menu.step(h, Vec2::X * speed);
                    }
                    remaining -= frame;
                }
                menu.pose()
            },
        )
    };
    let reference = run(1. / 240.);
    for hz in [30, 60, 120, 144, 165, 360] {
        for ((a, rows), (b, expected)) in run(1. / hz as f32).into_iter().zip(reference) {
            assert!(a.rect.center().distance(b.rect.center()) < 0.001);
            assert!((a.rect.width - b.rect.width).abs() < 0.001);
            assert!((a.radius - b.radius).abs() < 0.001);
            for (p, q) in rows.into_iter().zip(expected) {
                assert!(p.offset.distance(q.offset) < 0.001);
                assert!((p.opacity - q.opacity).abs() < 0.0001);
                assert!((p.softness - q.softness).abs() < 0.0001);
            }
        }
    }
}

#[test]
fn profile_defaults_bounds_and_live_reconfiguration() {
    let p: TransitionProfile = serde_json::from_str(r#"{"stagger":0}"#).unwrap();
    assert_eq!(p.open_seconds, TransitionProfile::default().open_seconds);
    let json = serde_json::to_string(&p).unwrap();
    assert_eq!(p, serde_json::from_str(&json).unwrap());
    assert!(serde_json::from_str::<TransitionProfile>(r#"{"unknown":1}"#).is_err());
    let mut menu = Menu::default();
    menu.body.set_profile(p);
    menu.body.set(true);
    menu.step(0.11, Vec2::ZERO);
    let before = menu.pose();
    assert_eq!(before.1[0], before.1[3]);
    menu.body.set_profile(TransitionProfile {
        open_seconds: f32::NAN,
        close_seconds: -1.,
        bounce: 10.,
        stagger: 2.,
    });
    let applied = menu.body.profile();
    assert_eq!(applied.open_seconds, p.open_seconds);
    assert_eq!(applied.close_seconds, 0.1);
    assert_eq!((applied.bounce, applied.stagger), (1., 0.8));
    assert_eq!(menu.pose(), before);
}

//! Public, renderer-independent response and time integration.
use glass_lab::fluid::{Cluster, Deformation, Droplet, MotionProfile, substeps};
use glass_lab::optics::{Glass, Rect, Vec2};

#[test]
fn two_small_rebounds_after_a_stop_at_different_refresh_rates() {
    for hz in [60, 120, 144, 165, 240] {
        let dt = 1. / hz as f32;
        let mut drop = Droplet::default();
        for _ in 0..hz {
            drop.step(dt, Vec2::splat(302.), Vec2::new(1800., 0.), 0.);
        }
        assert!((0.07..0.085).contains(&drop.sample().strain.x));
        assert!(drop.sample().flow.x > 0.15);
        let mut peaks = [0_f32; 3];
        for i in 1..=hz / 2 {
            let moving = drop.step(dt, Vec2::splat(302.), Vec2::ZERO, 0.);
            let t = i as f32 * dt;
            let x = drop.sample().strain.x;
            if t < 0.13 {
                peaks[0] = peaks[0].max(-x);
            } else if t < 0.20 {
                peaks[1] = peaks[1].max(x);
            } else {
                peaks[2] = peaks[2].max(x.abs());
            }
            if t > 0.44 {
                assert!(!moving, "still requesting frames at {hz} Hz");
            }
        }
        assert!((0.02..0.03).contains(&peaks[0]));
        assert!((0.27..0.38).contains(&(peaks[1] / peaks[0])));
        assert!(peaks[2] * 151. < 0.5);
        assert_eq!(drop.sample().flow, Vec2::ZERO);
        assert_eq!(drop.sample().strain, Vec2::ZERO);
    }
}

#[test]
fn pressure_is_local_bounded_and_reversible() {
    let size = Vec2::splat(260.);
    let base = Glass::new(Rect::centered(Vec2::new(40., 35.), size));
    let mut drop = Droplet::default();
    drop.set_grip(Vec2::new(0.7, 0.7));
    assert!(drop.step(0.05, size, Vec2::ZERO, 1.));
    let half = drop.sample();
    for dt in [0., f32::NAN, -1., f32::INFINITY] {
        drop.step(dt, size, Vec2::X, 0.);
        assert_eq!(half, drop.sample());
    }
    drop.step(0.1, size, Vec2::NAN, 1.);
    assert_eq!(half, drop.sample());
    for _ in 0..3 {
        drop.step(0.4, size, Vec2::ZERO, 1.);
    }
    assert!(!drop.step(0.01, size, Vec2::ZERO, 1.));
    let pressed = drop.apply(base);
    assert!(pressed.strain().y > 0.02 && pressed.strain().x.abs() < 1e-4);
    assert!(drop.sample().flow.x < 0. && drop.sample().flow.y < 0.);
    assert!(pressed.rect.width > base.rect.width && pressed.rect.width < 1.06 * base.rect.width);
    assert!(pressed.rect.center().distance(base.rect.center()) < 0.001);
    drop.step(0.1, size, Vec2::ZERO, 0.);
    assert!(drop.sample().scale < 1.);
    drop.step(0.4, size, Vec2::ZERO, 0.);
    assert_eq!(drop.sample(), Deformation::default());
}

#[test]
fn a_small_thumb_settles_before_a_lens() {
    let mut large = Droplet::default();
    let mut thumb = Droplet::default();
    let lens = Vec2::splat(302.);
    let knob = Vec2::new(42., 24.);
    let v = Vec2::new(1100., -610.);
    for _ in 0..3 {
        large.step(0.2, lens, v, 0.);
        thumb.step(0.2, knob, v, 0.);
    }
    assert!(large.sample().strain.length() > 1.4 * thumb.sample().strain.length());
    assert!(large.step(0.24, lens, Vec2::ZERO, 0.));
    assert!(!thumb.step(0.24, knob, Vec2::ZERO, 0.));
}

#[test]
fn profile_round_trip_and_live_change() {
    let mut drop = Droplet::default();
    let size = Vec2::splat(144.);
    let v = Vec2::Y * 800.;
    drop.step(0.1, size, v, 1.);
    let state = drop.sample();
    let profile: MotionProfile = serde_json::from_str(r#"{"inertia":0,"press":0}"#).unwrap();
    let json = serde_json::to_string(&profile).unwrap();
    assert_eq!(profile, serde_json::from_str(&json).unwrap());
    assert_eq!(profile.damping, 1.);
    drop.set_profile(profile);
    assert_eq!(drop.sample(), state);
    drop.step(0.4, size, v, 1.);
    assert_eq!(drop.sample(), Deformation::default());
    assert!(serde_json::from_str::<MotionProfile>(r#"{"unknown":5}"#).is_err());
}

#[test]
fn substeps_preserve_elapsed_time_and_bound_stalls() {
    for dt in [
        1. / 30.,
        1. / 60.,
        1. / 144.,
        1. / 165.,
        1. / 360.,
        0.0331,
        1.,
    ] {
        let steps = substeps(dt);
        assert!(steps.len() <= 96);
        assert!(substeps(dt).all(|h| h <= 1. / 240. + 1e-8));
        assert!((steps.sum::<f32>() - dt.min(0.4)).abs() < 1e-6);
    }
    for dt in [0., -0.5, f32::NAN, f32::INFINITY] {
        assert_eq!(substeps(dt).len(), 0);
    }
}

fn group() -> Cluster<2> {
    Cluster::new(
        54.,
        [(Vec2::new(-204., 34.), 84.), (Vec2::new(198., -47.), 75.)],
    )
    .unwrap()
}

#[test]
fn no_perpetual_motion_in_contact_or_after_separation() {
    for x in (-350..=350).step_by(5) {
        let mut drops = group();
        let p = Vec2::new(x as f32, 0.);
        drops.step(1. / 60., 108., p, Vec2::new(2500., -900.), 1., 0.);
        for _ in 0..6 {
            drops.step(0.4, 108., p, Vec2::ZERO, 1., 0.);
        }
        assert!(
            !drops.step(0.02, 108., p, Vec2::ZERO, 1., 0.),
            "moving at {x}"
        );
        let at = p + drops.offset();
        let radius = drops.merged_radius(108., 1., at);
        assert!((108.0..137.0).contains(&radius), "{x}: {radius}");
        for _ in 0..4 {
            drops.step(0.4, 108., p + Vec2::Y * 450., Vec2::ZERO, 1., 0.);
        }
        assert_eq!(drops.offset(), Vec2::ZERO);
        assert_eq!(drops.sample(), Deformation::default());
    }
}

#[test]
fn joining_and_separating_at_equal_times_across_rates() {
    let path = |hz: usize| {
        let mut drops = group();
        let mut time = 0.;
        let mut states = Vec::new();
        for (i, speed) in [-800., 1450., -650., 0.].into_iter().enumerate() {
            let duration = 0.2;
            let dt = 1. / hz as f32;
            let mut t = 0.;
            while t < duration {
                let h = dt.min(duration - t);
                time += h * speed;
                t += h;
                drops.step(
                    h,
                    108.,
                    Vec2::X * time,
                    Vec2::X * speed,
                    1.,
                    (i == 0) as u8 as f32,
                );
            }
            states.push((
                drops.sample(),
                drops.offset(),
                drops.satellites(1., Vec2::ZERO)[0].rect.center(),
            ));
        }
        states
    };
    let reference = path(240);
    for hz in [30, 60, 90, 120, 144, 165, 240, 360] {
        for ((a, p, x), (b, q, y)) in path(hz).into_iter().zip(&reference) {
            assert!(
                a.strain.distance(b.strain) < 0.003,
                "strain at {hz} Hz {a:?} {b:?}"
            );
            assert!(
                p.distance(*q) < 0.3 && x.distance(*y) < 0.45,
                "position at {hz} Hz {p:?} {q:?} {x:?} {y:?}"
            );
        }
    }
}

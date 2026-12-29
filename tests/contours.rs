use glass_lab::optics::{Glass, Rect, Shape, Vec2};

#[test]
fn contours_distinguish_straight_sides_from_a_full_lame_curve() {
    let panel = Glass::new(Rect::new(-100., -50., 200., 100.));
    let continuous = panel.shape(Shape::Continuous(20.));
    let square = panel.shape(Shape::Superellipse(4.));
    assert!(continuous.contains(Vec2::new(78., 50.)));
    assert!(!square.contains(Vec2::new(78., 50.)));
    // At 80% of both corner radii the quartic is still inside, unlike a circle.
    let near_corner = Vec2::new(96., 46.);
    assert!(continuous.contains(near_corner));
    assert!(!panel.shape(Shape::Rounded(20.)).contains(near_corner));
    assert!(!continuous.contains(Vec2::new(98., 48.)));
    assert!(square.contains(Vec2::new(80., 40.)));
    assert!(
        !panel
            .shape(Shape::Superellipse(2.))
            .contains(Vec2::new(80., 40.))
    );
    assert!(!continuous.contains(Vec2::NAN));
    assert!(!Glass::new(Rect::new(0., 0., 0., 8.)).contains(Vec2::ZERO));
    for (a, b) in [
        (Shape::Continuous(0.), Shape::Rounded(0.)),
        (Shape::Continuous(99.), Shape::Continuous(50.)),
        (Shape::Superellipse(1.), Shape::Superellipse(2.)),
        (Shape::Superellipse(20.), Shape::Superellipse(8.)),
        (Shape::Superellipse(f32::NAN), Shape::Superellipse(4.)),
    ] {
        for i in 0..=50 {
            let p = Vec2::new(90., i as f32);
            assert_eq!(panel.shape(a).contains(p), panel.shape(b).contains(p));
        }
    }
}

#[test]
fn diagonal_flow_preserves_projected_support() {
    let half = Vec2::new(94., 32.);
    let axes = Vec2::splat(22.);
    for (shape, radii, n) in [
        (Shape::Continuous(22.), axes, 4_f32),
        (Shape::Superellipse(2.), half, 2.),
        (Shape::Superellipse(5.5), half, 5.5),
    ] {
        for angle in [0., 0.18, 0.785, 1.76, 4.5] {
            let flow = Vec2::from_angle(angle) * 0.18;
            let across = flow.perp().normalize();
            let lens = Glass::new(Rect::centered(Vec2::ZERO, half * 2.))
                .shape(shape)
                .flow(flow)
                .deform(Vec2::new(0.1, -0.07));
            let stretch = lens.flow(Vec2::ZERO);
            // The center shifts by -1/4 of the signed peak-to-peak shear.
            let center = stretch.local_offset(lens.world_offset(Vec2::ZERO));
            let span = 4. * center.length() / flow.length();
            let mut sampled_span = 0_f32;
            for i in 0..512 {
                let p = Vec2::from_angle(std::f32::consts::TAU * i as f32 / 512.);
                let u = p.abs().powf(2. / n);
                let boundary = p.signum() * (half - radii + radii * u);
                let shifted = lens.world_offset(boundary);
                let shift = stretch.local_offset(shifted) - boundary;
                assert!(shift.length() <= 3. * center.length() + 0.001);
                assert!(lens.local_offset(shifted).distance(boundary) < 0.001);
                assert!(lens.contains(lens.world_offset(boundary * 0.999)));
                assert!(!lens.contains(lens.world_offset(boundary * 1.001)));
                sampled_span = sampled_span.max(across.dot(boundary));
            }
            assert!((sampled_span - span).abs() < 0.01);
        }
    }
}

#[cfg(feature = "drawing")]
#[test]
#[ignore = "requires a graphics adapter and Windows fonts"]
fn shapes_match_glass_ink_tint_and_pointer_at_fractional_scale() -> std::io::Result<()> {
    use glass_lab::optics::{Color, Material};
    use glass_lab::view::{self, Capture, Drawing, Gpu, Ink, Studio};
    let gpu = Gpu::new(&view::instance(), None)?;
    let mut studio = Studio::new(&gpu.device, view::RGBA);
    let size = (540, 120);
    let scale = 1.5;
    let capture = Capture::new(&gpu, size);
    let mut material = Material::clear();
    material.refraction = 0.;
    material.specular = 0.;
    material.shadow.opacity = 0.;
    material.tint = Some(Color::hex(0xffffff));
    let bg = Rect::new(0., 0., 360., 80.);
    let rect = Rect::new(8., 10., 104., 60.);
    let white = Ink(0xffffff, 1.);
    let black = Ink(0, 1.);
    for shape in [
        Shape::Continuous(25.),
        Shape::Superellipse(2.),
        Shape::Superellipse(3.5),
    ] {
        let lens = Glass::new(rect).shape(shape).material(material);
        let mut frame = Drawing::new(size, scale, 0);
        frame.underlay.fill(bg, 0., black);
        frame.accents.add(lens);
        frame.ink.fill_shape(Rect { x: 128., ..rect }, shape, white);
        let mask = Glass::new(Rect { x: 248., ..rect }).shape(shape);
        frame.ink.tint_through(&mask, white, |c| {
            c.fill(Rect::new(240., 0., 120., 80.), 0., black);
        });
        studio.draw(&gpu, capture.target(), &frame);
        let image = capture.read(&gpu)?;
        for y in 0..120 {
            for x in 0..180 {
                let point = (Vec2::new(x as f32, y as f32) + 0.5) / scale;
                let inside = lens.contains(point);
                let delta = (point - rect.center()).signum() * 0.8;
                if lens.contains(point + delta) != lens.contains(point - delta) {
                    continue;
                }
                for column in [0, 180, 360] {
                    let value = image[(x + column, y)][0];
                    assert_eq!(value > 128, inside, "{shape:?} at {point:?} in {column}");
                }
            }
        }
    }
    Ok(())
}

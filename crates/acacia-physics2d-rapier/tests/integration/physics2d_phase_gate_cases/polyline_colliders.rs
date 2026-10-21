use super::*;

/// Drop a radius-0.3 ball from `start` onto a static body carrying `shape`
/// at the origin, step `ticks` frames, and return the ball's final position
/// and whether it ever entered contact with the shape.
fn drop_ball_onto(shape: Collider2D, start: Vec2, ticks: u32) -> (Vec2, bool) {
    let mut app = new_app();

    let ground = app.world.spawn();
    app.world.insert(ground, make_static());
    app.world.insert(ground, shape);
    insert_transform_2d(&mut app.world, ground, Vec2::ZERO);

    let ball = app.world.spawn();
    app.world.insert(ball, make_dynamic(1.0));
    app.world.insert(ball, Collider2D::circle(0.3));
    insert_transform_2d(&mut app.world, ball, start);

    let mut touched = false;
    for _ in 0..ticks {
        app.update();
        touched |= collision_events_for_pair(&app, ball, ground)
            .iter()
            .any(|(_, _, kind)| *kind == "Enter");
    }
    let position = app.world.get::<GlobalTransform2D>(ball).unwrap().position;
    (position, touched)
}

// -------------------------------------------------------------------------
// Edge polyline — a ball dropped over the second segment of a three-point
// edge comes to rest on that segment, not only on the first one.
// -------------------------------------------------------------------------

#[test]
fn edge_polyline_stops_a_ball_on_its_second_segment() {
    // The first segment slopes down from (-4, 3) to the origin and covers
    // only x <= 0; the second runs flat along y = 0 out to x = 4.
    let edge = Collider2D::edge(vec![
        Vec2::new(-4.0, 3.0),
        Vec2::new(0.0, 0.0),
        Vec2::new(4.0, 0.0),
    ]);
    let (rest, touched) = drop_ball_onto(edge, Vec2::new(2.0, 5.0), 240);

    assert!(touched, "the ball should Enter contact with the polyline");
    assert!(
        rest.y > 0.2 && rest.y < 0.5,
        "the ball should rest on the flat second segment at y ~ 0.3, got {rest:?}"
    );
    assert!(
        rest.x > 0.0 && rest.x < 4.0,
        "the ball should stay over the second segment, got {rest:?}"
    );
}

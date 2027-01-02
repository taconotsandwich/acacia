use super::*;
use acacia_core::engine::EntityBits;

/// Drop a radius-0.3 ball from `start` onto a static body carrying `shape`
/// at the origin, step `ticks` frames, and return the ball's final position
/// and whether it ever entered contact with the shape.
fn drop_ball_onto(shape: Collider2D, start: Vector2, ticks: u32) -> (Vector2, bool) {
    let mut app = new_app();

    let ground = app.world.spawn();
    app.world.insert(ground, make_static());
    app.world.insert(ground, shape);
    insert_transform_2d(&mut app.world, ground, Vector2::ZERO);

    let ball = app.world.spawn();
    app.world.insert(ball, make_dynamic(1.0));
    app.world.insert(ball, circle(0.3));
    insert_transform_2d(&mut app.world, ball, start);

    let mut touched = false;
    for _ in 0..ticks {
        app.update();
        touched |= collision_events_for_pair(&app, ball, ground)
            .iter()
            .any(|(_, _, kind)| *kind == "Enter");
    }
    let position = app.world.get::<WorldTransform2D>(ball).unwrap().position();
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
    let edge = collider(ColliderShape2D::Edge {
        points: vec![Vector2::new(-4.0, 3.0), Vector2::new(0.0, 0.0), Vector2::new(4.0, 0.0)],
    });
    let (rest, touched) = drop_ball_onto(edge, Vector2::new(2.0, 5.0), 240);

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

// -------------------------------------------------------------------------
// Concave polygon — a U-shaped static polygon, given in either winding, lets
// a ball dropped over its notch fall in and rest on the notch floor instead
// of on the convex hull across the top.
// -------------------------------------------------------------------------

#[test]
fn ball_falls_into_the_notch_of_a_concave_polygon() {
    // Counter-clockwise U: a 6 x 3 block with a 2-wide, 2-deep notch cut
    // down from the top centre, so the notch floor sits at y = 1 and the
    // rims at y = 3.
    let ccw = vec![
        Vector2::new(-3.0, 0.0),
        Vector2::new(3.0, 0.0),
        Vector2::new(3.0, 3.0),
        Vector2::new(1.0, 3.0),
        Vector2::new(1.0, 1.0),
        Vector2::new(-1.0, 1.0),
        Vector2::new(-1.0, 3.0),
        Vector2::new(-3.0, 3.0),
    ];
    let cw: Vec<Vector2> = ccw.iter().rev().copied().collect();

    for (winding, vertices) in [("counter-clockwise", ccw), ("clockwise", cw)] {
        let shape = collider(ColliderShape2D::Polygon { vertices });
        let (rest, touched) = drop_ball_onto(shape, Vector2::new(0.0, 5.0), 240);

        assert!(touched, "{winding}: the ball should Enter contact with the polygon");
        assert!(
            rest.y > 1.1 && rest.y < 1.6,
            "{winding}: the ball should rest on the notch floor at y ~ 1.3, got {rest:?}"
        );
        assert!(
            rest.x.abs() < 1.0,
            "{winding}: the ball should stay inside the notch, got {rest:?}"
        );
    }
}

// -------------------------------------------------------------------------
// Self-intersecting polygon — a bowtie outline has no inside to decompose,
// so the backend skips it (with a warning) and the entity gets no collider.
// -------------------------------------------------------------------------

#[test]
fn self_intersecting_polygon_is_skipped_with_a_warning() {
    use acacia_physics2d::PhysicsBackend2D;
    use std::sync::{Arc, Mutex};

    let warnings = Arc::new(Mutex::new(Vec::new()));
    let output = warnings.clone();
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_max_level(tracing::Level::WARN)
        .with_writer(move || WarningWriter(output.clone()))
        .finish();
    let _guard = acacia_tracing_test_support::set_subscriber(subscriber);

    let mut backend = RapierBackend2D::new();
    let bowtie = Entity::new(1, 0);
    let outline = collider(ColliderShape2D::Polygon {
        vertices: vec![
            Vector2::new(-1.0, -1.0),
            Vector2::new(1.0, 1.0),
            Vector2::new(1.0, -1.0),
            Vector2::new(-1.0, 1.0),
        ],
    });
    backend.sync_entity(bowtie, &make_static(), Vector2::ZERO, 0.0, Some(&outline));
    assert!(backend.lookup_body(bowtie).is_some());
    assert!(
        backend.lookup_collider(bowtie).is_none(),
        "a self-intersecting polygon must not produce a rapier collider"
    );
    let warnings = String::from_utf8(warnings.lock().unwrap().clone()).unwrap();
    assert!(warnings.contains("outline intersects itself"), "{warnings}");
}

struct WarningWriter(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for WarningWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

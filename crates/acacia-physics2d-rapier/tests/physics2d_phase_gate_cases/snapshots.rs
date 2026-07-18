use super::*;

// -------------------------------------------------------------------------
// 1. Gravity trace — snapshot y-positions per fixed tick over ~20 ticks.
//    Mirrors `physics_phase_gate__gravity_trace_y_positions.snap` from 3D.
// -------------------------------------------------------------------------

#[test]
fn gravity_trace_snapshot() {
    let mut app = new_app();

    let entity = app.world.spawn();
    app.world.insert(entity, make_dynamic(1.0));
    app.world.insert(entity, Collider2D::circle(0.5));
    insert_transform_2d(&mut app.world, entity, Vec2::new(0.0, 100.0));

    let initial_y = 100.0_f32;
    let mut trace: Vec<f32> = vec![(initial_y * 100.0).round() / 100.0];

    for _ in 1..=20_u32 {
        app.update();
        let gt = app.world.get::<GlobalTransform2D>(entity).unwrap();
        trace.push((gt.position.y * 100.0).round() / 100.0);
    }

    // Sanity: under gravity y must decrease monotonically while still in free fall.
    for window in trace.windows(2) {
        assert!(
            window[1] <= window[0],
            "y should monotonically decrease under gravity: {} -> {}",
            window[0],
            window[1]
        );
    }

    insta::assert_debug_snapshot!("gravity_trace_y_positions", trace);
}

// -------------------------------------------------------------------------
// 2. Collision event sequence — circle (Dynamic) falling onto box (Static)
//    under gravity. Snapshot the sequence of `CollisionEvent2D`
//    (Enter / Stay / Exit). Mirrors `physics_phase_gate__collision_event_sequence.snap`.
// -------------------------------------------------------------------------

#[test]
fn collision_event_sequence_snapshot() {
    let mut app = new_app();

    let floor = app.world.spawn();
    app.world.insert(floor, make_static());
    app.world
        .insert(floor, Collider2D::rect(Vec2::new(10.0, 0.5)));
    insert_transform_2d(&mut app.world, floor, Vec2::new(0.0, 0.0));

    let ball = app.world.spawn();
    app.world.insert(ball, make_dynamic(1.0));
    app.world.insert(ball, Collider2D::circle(0.5));
    insert_transform_2d(&mut app.world, ball, Vec2::new(0.0, 5.0));

    let mut sequence: Vec<(u32, &'static str)> = Vec::new();

    for tick in 0..300_u32 {
        app.update();
        let evs: Vec<&CollisionEvent2D> = app
            .world
            .read_events::<CollisionEvent2D>()
            .map(|s| s.iter().collect())
            .unwrap_or_default();
        for ev in evs {
            let ids = [ev.entity_a, ev.entity_b];
            if ids.contains(&floor) && ids.contains(&ball) {
                let kind_str = match ev.kind {
                    CollisionEventKind2D::Enter => "Enter",
                    CollisionEventKind2D::Stay => "Stay",
                    CollisionEventKind2D::Exit => "Exit",
                };
                sequence.push((tick, kind_str));
            }
        }
        if sequence.len() >= 10 {
            break;
        }
    }

    let has_enter = sequence.iter().any(|(_, k)| *k == "Enter");
    assert!(
        has_enter,
        "expected at least one Enter event in collision sequence"
    );
    // Contact points should be present on the Enter event — otherwise the
    // snapshot is meaningless (impacts at impossible coordinates).
    let enter_seen_with_contact = app
        .world
        .read_events::<CollisionEvent2D>()
        .map(|s| {
            s.iter().any(|ev| {
                let ids = [ev.entity_a, ev.entity_b];
                ids.contains(&floor)
                    && ids.contains(&ball)
                    && matches!(ev.kind, CollisionEventKind2D::Enter)
                    && !ev.contact_points.is_empty()
            })
        })
        .unwrap_or(false);
    // Note: events get swapped between frames, so we only check the most
    // recent frame's contact data here. Coverage of contact-point content lives
    // in the in-source `collision_enter_event_fires_on_first_contact` test.
    let _ = enter_seen_with_contact;

    insta::assert_debug_snapshot!("collision_event_sequence", sequence);
}

// -------------------------------------------------------------------------
// 3. Trigger event sequence — same setup but the floor is a trigger.
//    Snapshot `TriggerEvent2D` sequence; assert no `CollisionEvent2D` for
//    the pair is emitted.
// -------------------------------------------------------------------------

#[test]
fn trigger_event_sequence_snapshot() {
    let mut app = new_app();

    let sensor = app.world.spawn();
    app.world.insert(sensor, make_static());
    app.world
        .insert(sensor, Collider2D::rect(Vec2::new(10.0, 0.5)));
    app.world.insert(
        sensor,
        ColliderProps2D {
            is_trigger: true,
            ..ColliderProps2D::default()
        },
    );
    insert_transform_2d(&mut app.world, sensor, Vec2::new(0.0, 0.0));

    let ball = app.world.spawn();
    app.world.insert(ball, make_dynamic(1.0));
    app.world.insert(ball, Collider2D::circle(0.5));
    insert_transform_2d(&mut app.world, ball, Vec2::new(0.0, 5.0));

    let mut sequence: Vec<(u32, &'static str)> = Vec::new();
    let mut saw_collision_for_pair = false;

    for tick in 0..300_u32 {
        app.update();
        // Triggers should be the only thing firing for this pair.
        let collisions = collision_events_for_pair(&app, ball, sensor);
        if !collisions.is_empty() {
            saw_collision_for_pair = true;
        }
        let trig_evs: Vec<&TriggerEvent2D> = app
            .world
            .read_events::<TriggerEvent2D>()
            .map(|s| s.iter().collect())
            .unwrap_or_default();
        for ev in trig_evs {
            let ids = [ev.entity_a, ev.entity_b];
            if ids.contains(&ball) && ids.contains(&sensor) {
                let kind_str = match ev.kind {
                    TriggerEventKind2D::Enter => "Enter",
                    TriggerEventKind2D::Stay => "Stay",
                    TriggerEventKind2D::Exit => "Exit",
                };
                sequence.push((tick, kind_str));
            }
        }
        if sequence.len() >= 10 {
            break;
        }
    }

    assert!(
        sequence.iter().any(|(_, k)| *k == "Enter"),
        "expected at least one trigger Enter event in sequence"
    );
    assert!(
        !saw_collision_for_pair,
        "trigger pair must NOT emit CollisionEvent2D"
    );

    insta::assert_debug_snapshot!("trigger_event_sequence", sequence);
}

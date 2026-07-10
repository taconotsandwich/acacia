use super::*;

// ---------------------------------------------------------------------------
// Test 1: replication + interest gating
// ---------------------------------------------------------------------------

fn build_server_rep_interest(fabric: &LoopbackFabric, port: u16) -> App {
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(port),
        })
        .same_thread();
    let rep = ReplicationPlugin::server(&plugin);
    rep.replicate::<Health>();
    app.add_plugin(plugin);
    // Interest before Replication per canonical order.
    let tracker = InterestTracker::new(InterestConfig::new(50.0));
    // We'll add the client connection after pump.
    app.add_resource(tracker);
    // NB: We don't use the InterestPlugin here because we want to drive the
    // tracker manually in the test. We also need to add it through the
    // ECS register so `iter_component_by_id` for NetworkOwner works.
    app.add_plugin(rep);
    app.world
        .resource::<Net>()
        .start_server(addr(port))
        .expect("start server");
    app.run_once();
    app
}

fn build_client_rep(fabric: &LoopbackFabric, port: u16) -> App {
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(port),
        })
        .same_thread();
    let rep = ReplicationPlugin::client(&plugin);
    rep.replicate::<Health>();
    app.add_plugin(plugin);
    app.add_plugin(rep);
    app.run_once();
    app
}

#[test]
fn replication_plus_interest_gates_per_client() {
    let fabric = LoopbackFabric::new();
    let mut server = build_server_rep_interest(&fabric, 8010);
    let mut client = build_client_rep(&fabric, 8011);

    client.world.resource::<Net>().connect(addr(8010)).unwrap();
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, _c| !s.world.resource::<Net>().connections().is_empty(),
            50
        ),
        "client did not connect"
    );

    // Get the client conn id and register it with the tracker.
    let conn = *server
        .world
        .resource::<Net>()
        .connections()
        .first()
        .unwrap();
    {
        let tracker = server.world.resource_mut::<InterestTracker>();
        tracker.add_client(conn);
        tracker.set_view_origin(conn, Vec3::ZERO);
    }

    // Spawn TWO entities on the server, one inside and one outside the
    // interest radius (50m). Track both with the tracker.
    let inside_entity = server.world.spawn();
    server.world.insert(
        inside_entity,
        Health {
            current: 100.0,
            max: 100.0,
        },
    );
    let outside_entity = server.world.spawn();
    server.world.insert(
        outside_entity,
        Health {
            current: 50.0,
            max: 50.0,
        },
    );
    {
        let tracker = server.world.resource_mut::<InterestTracker>();
        tracker.track_entity(inside_entity, Vec3::new(5.0, 0.0, 0.0));
        tracker.track_entity(outside_entity, Vec3::new(1000.0, 0.0, 0.0));
    }

    // Client pre-spawns matching entities.
    let client_inside = client.world.spawn();
    let client_outside = client.world.spawn();
    assert_eq!(client_inside, inside_entity);
    assert_eq!(client_outside, outside_entity);

    // We need to drive the InterestTracker manually because we did not add
    // the InterestPlugin (we wanted full control to assert the gating).
    // Run the three-phase update once before each tick.
    //
    // W10 correctness #8: the prior raw-pointer "split-borrow" pattern that
    // synthesised `&mut InterestTracker` from `world.resource_mut` while
    // simultaneously reborrowing `&server.world` violated Stacked Borrows.
    // We now use the explicit phase-1 (`plan_update`) / phase-2
    // (`resolve_custom`) / phase-3 (`apply_update`) split that the
    // `net_interest` system uses; the three borrows never overlap.
    let drive = |server: &mut App| {
        let plan = server.world.resource::<InterestTracker>().plan_update();
        let resolved = plan.resolve_custom(&server.world);
        server
            .world
            .resource_mut::<InterestTracker>()
            .apply_update(resolved);
    };

    // First, drive a few ticks with the tracker updating before each.
    let mut iters = 0;
    while iters < 50 {
        drive(&mut server);
        server.update();
        client.update();
        // Stop once the client sees the inside entity replicated.
        let has_inside = client
            .world
            .get_component::<Health>(client_inside)
            .is_some();
        if has_inside {
            break;
        }
        iters += 1;
    }
    assert!(
        iters < 50,
        "client never received inside entity within 50 ticks"
    );

    // Inside entity replicated, outside entity did NOT (relevancy gating).
    assert_eq!(
        client.world.get_component::<Health>(client_inside),
        Some(&Health {
            current: 100.0,
            max: 100.0
        })
    );
    assert_eq!(
        client.world.get_component::<Health>(client_outside),
        None,
        "outside entity should NOT have been replicated (interest gating)"
    );

    // Move the outside entity inside the radius. It should now replicate.
    {
        let tracker = server.world.resource_mut::<InterestTracker>();
        tracker.update_position(outside_entity, Vec3::new(10.0, 0.0, 0.0));
    }
    let mut moved_iters = 0;
    while moved_iters < 50 {
        drive(&mut server);
        server.update();
        client.update();
        if client
            .world
            .get_component::<Health>(client_outside)
            .is_some()
        {
            break;
        }
        moved_iters += 1;
    }
    assert!(
        moved_iters < 50,
        "outside entity never replicated after moving into radius"
    );
    assert_eq!(
        client.world.get_component::<Health>(client_outside),
        Some(&Health {
            current: 50.0,
            max: 50.0
        })
    );
}

#[test]
fn interest_reentry_refreshes_after_ack_advances_while_absent() {
    let fabric = LoopbackFabric::new();
    let mut server = build_server_rep_interest(&fabric, 8012);
    let mut client = build_client_rep(&fabric, 8013);

    client.world.resource::<Net>().connect(addr(8012)).unwrap();
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, _c| !s.world.resource::<Net>().connections().is_empty(),
            50
        ),
        "client did not connect"
    );

    let conn = server.world.resource::<Net>().connections()[0];
    {
        let tracker = server.world.resource_mut::<InterestTracker>();
        tracker.add_client(conn);
        tracker.set_view_origin(conn, Vec3::ZERO);
    }

    let entity_a = server.world.spawn();
    server.world.insert(
        entity_a,
        Health {
            current: 100.0,
            max: 100.0,
        },
    );
    let entity_b = server.world.spawn();
    server.world.insert(
        entity_b,
        Health {
            current: 200.0,
            max: 200.0,
        },
    );
    {
        let tracker = server.world.resource_mut::<InterestTracker>();
        tracker.track_entity(entity_a, Vec3::new(5.0, 0.0, 0.0));
        tracker.track_entity(entity_b, Vec3::new(10.0, 0.0, 0.0));
    }

    let client_a = client.world.spawn();
    let client_b = client.world.spawn();
    assert_eq!(client_a, entity_a);
    assert_eq!(client_b, entity_b);

    let drive_interest = |server: &mut App| {
        let plan = server.world.resource::<InterestTracker>().plan_update();
        let resolved = plan.resolve_custom(&server.world);
        server
            .world
            .resource_mut::<InterestTracker>()
            .apply_update(resolved);
    };

    let mut initial_state_acked = false;
    for _ in 0..50 {
        drive_interest(&mut server);
        server.update();
        client.update();

        let client_has_both = client.world.get_component::<Health>(client_a).is_some()
            && client.world.get_component::<Health>(client_b).is_some();
        let server_has_both_baselines = server
            .world
            .resource::<ReplicationAcks>()
            .get(conn)
            .is_some_and(|state| {
                state
                    .baselines
                    .keys()
                    .any(|(entity, _component)| *entity == entity_a)
                    && state
                        .baselines
                        .keys()
                        .any(|(entity, _component)| *entity == entity_b)
            });
        if client_has_both && server_has_both_baselines {
            initial_state_acked = true;
            break;
        }
    }
    assert!(initial_state_acked, "initial state was not acknowledged");

    server
        .world
        .resource_mut::<InterestTracker>()
        .update_position(entity_a, Vec3::new(1000.0, 0.0, 0.0));
    drive_interest(&mut server);
    server.update();
    client.update();

    let ack_state = server
        .world
        .resource::<ReplicationAcks>()
        .get(conn)
        .unwrap();
    assert!(
        !ack_state
            .baselines
            .keys()
            .any(|(entity, _component)| *entity == entity_a),
        "interest exit must discard the acknowledged baseline"
    );
    assert!(
        !ack_state
            .pending_records()
            .keys()
            .any(|(entity, _component)| *entity == entity_a),
        "interest exit must discard pending snapshots"
    );

    server
        .world
        .get_component_mut::<Health>(entity_a)
        .unwrap()
        .current = 125.0;
    drive_interest(&mut server);
    server.update();
    client.update();
    let absent_change_tick = server.world.resource::<ReplicationClock>().current();

    server
        .world
        .get_component_mut::<Health>(entity_b)
        .unwrap()
        .current = 225.0;

    let mut unrelated_update_acked = false;
    for _ in 0..50 {
        drive_interest(&mut server);
        server.update();
        client.update();

        let client_has_update = client
            .world
            .get_component::<Health>(client_b)
            .is_some_and(|health| health.current == 225.0);
        let ack_advanced = server
            .world
            .resource::<ReplicationAcks>()
            .get(conn)
            .is_some_and(|state| state.last_acked_tick > absent_change_tick);
        if client_has_update && ack_advanced {
            unrelated_update_acked = true;
            break;
        }
    }
    assert!(
        unrelated_update_acked,
        "the unrelated entity did not advance the connection ack"
    );

    server
        .world
        .resource_mut::<InterestTracker>()
        .update_position(entity_a, Vec3::new(5.0, 0.0, 0.0));

    let mut refreshed = false;
    for _ in 0..50 {
        drive_interest(&mut server);
        server.update();
        client.update();
        if client
            .world
            .get_component::<Health>(client_a)
            .is_some_and(|health| health.current == 125.0)
        {
            refreshed = true;
            break;
        }
    }
    assert!(
        refreshed,
        "entity must receive a full refresh after re-entering interest"
    );
}

// ---------------------------------------------------------------------------
// Test 2: replication + interpolation w/ W6 fan-out
// ---------------------------------------------------------------------------

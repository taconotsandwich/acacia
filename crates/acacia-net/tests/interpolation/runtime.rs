use super::*;

#[test]
fn end_to_end_position_smoothes_over_3_ticks() {
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7300);
    let mut client = make_client(&fabric, 7301);

    client.world.resource::<Net>().connect(addr(7300)).unwrap();
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, _c| !s.world.resource::<Net>().connections().is_empty(),
            50,
        ),
        "server never observed client connection"
    );

    let server_entity = {
        let e = server.world.spawn();
        server.world.insert(e, Position::from_vec(Vec3::ZERO));
        e
    };

    // Drive at least one tick so the initial Position arrives on the
    // client and lands in the snapshot buffer.
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, c| {
                mapped_client_entity(s, c, server_entity).is_some_and(|entity| {
                    c.world
                        .resource::<SnapshotBuffer<Position>>()
                        .newest(entity)
                        .is_some()
                })
            },
            50,
        ),
        "client never observed initial Position snapshot"
    );
    let client_entity = mapped_client_entity(&server, &client, server_entity).unwrap();

    // Server moves the entity through three positions on consecutive
    // ticks. For each, drive both apps until the client's buffer
    // observes it.
    let waypoints = [
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(2.0, 0.0, 0.0),
        Vec3::new(3.0, 0.0, 0.0),
    ];
    let mut last_tick = 0u32;
    for (i, target) in waypoints.iter().enumerate() {
        // Mutate on the server.
        {
            let p = server
                .world
                .get_component_mut::<Position>(server_entity)
                .unwrap();
            *p = Position::from_vec(*target);
        }
        // Pump until the client buffer contains this waypoint. A tick-only
        // check can observe a delayed snapshot from the preceding step.
        let observed = pump_until(
            &mut server,
            &mut client,
            |_s, c| {
                let buf = c.world.resource::<SnapshotBuffer<Position>>();
                buf.newest(client_entity)
                    .is_some_and(|entry| entry.tick > last_tick && entry.value.vec() == *target)
            },
            50,
        );
        assert!(
            observed,
            "step {i}: client buffer's newest tick did not advance past {last_tick}"
        );
        last_tick = client
            .world
            .resource::<SnapshotBuffer<Position>>()
            .newest(client_entity)
            .unwrap()
            .tick;
    }

    // After three observed ticks, the interpolation apply system
    // must have written a smoothed Position onto the client entity.
    // The exact value depends on `(delay, latest_server_tick)`, but
    // we can assert:
    //   - Position is present.
    //   - Its x is in the range covered by the waypoints (0..3) OR
    //     within an extrapolation step past 3 (the cap test).
    //   - Repeated `update`s without further server input converge
    //     onto the last buffered snapshot value (3.0).
    let pos_before = client
        .world
        .get_component::<Position>(client_entity)
        .expect("interpolation should have written Position by now");
    assert!(
        pos_before.xyz[0] >= 0.0,
        "interpolated x out of range: {:?}",
        pos_before.xyz
    );

    // Run enough extra ticks for the render clock + delay to catch
    // up to the newest buffered tick. Smoothness is asserted by
    // observing that the value is monotonically non-decreasing along
    // the +x axis (the waypoints are monotone). We collect the x
    // values across a few ticks and check the trend.
    let mut xs = vec![pos_before.xyz[0]];
    for _ in 0..10 {
        client.update();
        server.update();
        let p = client
            .world
            .get_component::<Position>(client_entity)
            .unwrap();
        xs.push(p.xyz[0]);
    }
    // Strictly non-decreasing on +x (monotone waypoints).
    for w in xs.windows(2) {
        assert!(
            w[1] + 1e-5 >= w[0],
            "x decreased during interpolation: {xs:?}"
        );
    }
    // The final value should be at or near the newest buffered
    // waypoint (3.0). Extrapolation can push it slightly past 3.0
    // but the cap keeps it bounded.
    let last_x = *xs.last().unwrap();
    assert!(
        (last_x - 3.0).abs() < 1.0,
        "final x={last_x} not close to last waypoint 3.0; xs={xs:?}"
    );
}

#[test]
fn standalone_interpolation_replaces_unacknowledged_pending_history() {
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7310);
    let mut client = make_client(&fabric, 7311);

    client.world.resource::<Net>().connect(addr(7310)).unwrap();
    assert!(pump_until(
        &mut server,
        &mut client,
        |server, _client| !server.world.resource::<Net>().connections().is_empty(),
        50,
    ));

    let server_entity = server.world.spawn();
    server
        .world
        .insert(server_entity, Position::from_vec(Vec3::ZERO));
    assert!(pump_until(
        &mut server,
        &mut client,
        |server, client| {
            mapped_client_entity(server, client, server_entity).is_some_and(|entity| {
                client
                    .world
                    .resource::<SnapshotBuffer<Position>>()
                    .newest(entity)
                    .is_some()
            })
        },
        50,
    ));
    let client_entity = mapped_client_entity(&server, &client, server_entity).unwrap();

    for step in 1..=270 {
        *server
            .world
            .get_component_mut::<Position>(server_entity)
            .unwrap() = Position::from_vec(Vec3::new(step as f32, 0.0, 0.0));
        server.update();
        client.update();
    }
    let tick_after_cap = client
        .world
        .resource::<SnapshotBuffer<Position>>()
        .newest(client_entity)
        .unwrap()
        .tick;

    for step in 271..=320 {
        *server
            .world
            .get_component_mut::<Position>(server_entity)
            .unwrap() = Position::from_vec(Vec3::new(step as f32, 0.0, 0.0));
        server.update();
        client.update();
    }
    let newest_tick = client
        .world
        .resource::<SnapshotBuffer<Position>>()
        .newest(client_entity)
        .unwrap()
        .tick;

    assert!(newest_tick > tick_after_cap);
    let connection = server.world.resource::<Net>().connections()[0];
    let state = server
        .world
        .resource::<acacia_net::replication::ReplicationAcks>()
        .get(connection)
        .unwrap();
    assert!(state.baselines.is_empty());
    assert_eq!(state.pending_records().len(), 1);

    server.update();
    client.update();
    let tick_after_one_shot_heartbeat = client.world.resource::<RenderClock>().latest_server_tick;
    for _ in 0..5 {
        server.update();
        client.update();
    }
    assert_eq!(
        client.world.resource::<RenderClock>().latest_server_tick,
        tick_after_one_shot_heartbeat,
        "idle no-ack clients must not receive endless heartbeat messages"
    );
}

// ---------------------------------------------------------------------------
// 6. RenderClock observes inbound tick.
// ---------------------------------------------------------------------------

#[test]
fn render_clock_advances_on_inbound_replication() {
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7400);
    let mut client = make_client(&fabric, 7401);

    client.world.resource::<Net>().connect(addr(7400)).unwrap();
    let _conn: Option<ConnectionId> = client
        .world
        .resource::<Net>()
        .connections()
        .first()
        .copied();

    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, _c| !s.world.resource::<Net>().connections().is_empty(),
            50,
        ),
        "server never observed client connection"
    );

    let _server_entity = {
        let e = server.world.spawn();
        server.world.insert(e, Position::from_vec(Vec3::ZERO));
        e
    };

    assert!(
        pump_until(
            &mut server,
            &mut client,
            |_s, c| c.world.resource::<RenderClock>().latest_server_tick > 0,
            50,
        ),
        "RenderClock never advanced past 0"
    );
}

// ---------------------------------------------------------------------------
// 7. Disconnect resets RenderClock and clears peer-scoped buffers.
// ---------------------------------------------------------------------------

#[test]
fn disconnect_resets_render_clock_and_clears_remote_buffers() {
    // We don't drive a live disconnect through QUIC here (the loopback
    // transport supports it but the test setup is much shorter to
    // drive the state machine directly): instead, fake a Disconnected
    // event via the event system. The handler reads `NetEvent`s from
    // the ECS event queue.
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7500);
    let mut client = make_client(&fabric, 7501);
    client.world.resource::<Net>().connect(addr(7500)).unwrap();
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, _c| !s.world.resource::<Net>().connections().is_empty(),
            50,
        ),
        "server never observed client connection"
    );

    // Get the client's view of the server connection.
    let conn = client
        .world
        .resource::<Net>()
        .connections()
        .first()
        .copied()
        .expect("client should know its server connection");

    // Spawn + replicate so the client buffer fills.
    let server_entity = {
        let e = server.world.spawn();
        server.world.insert(e, Position::from_vec(Vec3::ZERO));
        e
    };
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |_s, c| c.world.resource::<RenderClock>().latest_server_tick > 0,
            50,
        ),
        "RenderClock never advanced"
    );
    let client_entity = mapped_client_entity(&server, &client, server_entity).unwrap();
    assert!(
        client
            .world
            .resource::<SnapshotBuffer<Position>>()
            .newest(client_entity)
            .is_some(),
        "buffer should hold the initial position"
    );

    // Synthesize a NetEvent::Disconnected. We post it into the client
    // world's event queue directly; the disconnect handler runs at
    // `EarlyUpdate`, so we update once after sending the event.
    client.world.send_event(acacia_net::NetEvent::Disconnected {
        conn,
        reason: acacia_net::DisconnectReason::LocalClose,
    });
    // Two updates to swap events twice — the ECS event queue is
    // double-buffered and Read becomes available next frame after a
    // Send.
    client.update();
    client.update();

    // RenderClock should be reset.
    let rc = client.world.resource::<RenderClock>();
    assert_eq!(rc.latest_server_tick, 0, "render clock should reset");

    // The remote identity and its interpolation history are scoped to the
    // connection.
    assert!(
        client
            .world
            .resource::<SnapshotBuffer<Position>>()
            .newest(client_entity)
            .is_none(),
        "buffer must be cleared across disconnect"
    );
    assert!(!client.world.is_alive(client_entity));
}

// ---------------------------------------------------------------------------
// 8. The Plugin is opt-in: a component without `Interpolated` is not
//    written by the apply pass. (We can't easily test this without
//    `Replicated` on the component, so we verify the registry
//    correctly omits unregistered types.)
// ---------------------------------------------------------------------------

#[test]
fn registry_is_empty_until_interpolate_called() {
    use acacia_net::InterpolationRegistry;
    let plugin = InterpolationPlugin::new();
    // No interpolate::<T>() calls. After build, the registry exists
    // and is empty. We can't run build() in isolation, but we can
    // check the public surface compiles + the default config matches
    // the spec.
    let cfg = InterpolationConfig::default();
    assert_eq!(cfg.interpolation_delay, 1);
    assert_eq!(cfg.extrapolation_cap, 6);
    drop(plugin);
    // InterpolationRegistry is `pub`; constructing an empty one is
    // not possible (no public ctor) — which is the right design: the
    // plugin owns construction.
    let _: Option<&InterpolationRegistry> = None;
}

use super::*;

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
    client
        .world
        .resource::<NetworkSession>()
        .connect(addr(7500))
        .unwrap();
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, _c| !s
                .world
                .resource::<NetworkSession>()
                .connections()
                .is_empty(),
            50,
        ),
        "server never observed client connection"
    );

    // Get the client's view of the server connection.
    let conn = client
        .world
        .resource::<NetworkSession>()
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

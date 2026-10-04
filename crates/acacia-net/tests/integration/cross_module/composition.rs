use super::support::*;
use super::*;

// ---------------------------------------------------------------------------
// Test 2: replication + interpolation w/ W6 fan-out
// ---------------------------------------------------------------------------

#[test]
fn replication_plus_interpolation_coexist_via_fanout() {
    let fabric = LoopbackFabric::new();
    let mut server = build_server_rep_position(&fabric, 8020);
    let mut client = build_client_rep_plus_interp(&fabric, 8021);

    client
        .world
        .resource::<NetworkSession>()
        .connect(addr(8020))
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
            50
        ),
        "no connection"
    );

    let server_entity = server.world.spawn();
    server
        .world
        .insert(server_entity, Position::from_vec(Vec3::ZERO));

    // Drive ticks until the client *both* has Position written by the
    // replication apply path AND the snapshot buffer is non-empty
    // (interpolation also saw the fan-out). This is the W6 win: both
    // consumers see the same message through the fan-out.
    let observed = pump_until(
        &mut server,
        &mut client,
        |s, c| {
            mapped_client_entity(s, c, server_entity).is_some_and(|entity| {
                let has_component = c.world.get_component::<Position>(entity).is_some();
                let buf_has = c
                    .world
                    .resource::<SnapshotBuffer<Position>>()
                    .newest(entity)
                    .is_some();
                has_component && buf_has
            })
        },
        50,
    );
    assert!(
        observed,
        "both replication and interpolation should have observed the snapshot via the W6 fan-out"
    );
    let client_entity = mapped_client_entity(&server, &client, server_entity).unwrap();

    // Verify the replication apply was the *canonical* drainer: even after
    // mutations on the server, the replication's apply pass continues to
    // write the live component on the client. The interpolation buffer
    // only ingests `full = true` entries, so after baselining it may not
    // advance further on deltas — that's by design (see
    // `interpolation/systems.rs::net_interp_ingest` doc). The W6 win
    // tested here is that the replication apply did NOT silently no-op
    // because interpolation stole the inbox.
    let initial_x = client
        .world
        .get_component::<Position>(client_entity)
        .unwrap()
        .xyz[0];
    assert!(
        (initial_x - 0.0).abs() < 0.001,
        "client Position should match server's initial zero"
    );

    // Mutate and verify replication's apply path continues to push
    // updates into the live component (the dual-consumer collision is
    // resolved).
    server
        .world
        .insert(server_entity, Position::from_vec(Vec3::new(7.0, 0.0, 0.0)));
    let propagated = pump_until(
        &mut server,
        &mut client,
        |_s, c| {
            c.world
                .get_component::<Position>(client_entity)
                .map(|p| (p.xyz[0] - 7.0).abs() < 0.001)
                .unwrap_or(false)
        },
        50,
    );
    assert!(
        propagated,
        "replication apply did not propagate after baseline was established (W6 fan-out should not steal the inbox)"
    );

    // And the W6 fan-out resource exists and is reset at end of frame.
    let applied = client.world.resource::<ReplicationApplied>();
    assert!(
        applied.is_empty(),
        "ReplicationApplied should be cleared at end of frame"
    );
}

// ---------------------------------------------------------------------------
// Test 3: authority clamping reaches the wire via replication
// ---------------------------------------------------------------------------

fn build_server_auth_rep(fabric: &LoopbackFabric, port: u16) -> App {
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(port),
        })
        .same_thread();
    let rep = ReplicationPlugin::server(&plugin);
    rep.replicate::<ReplicatedVelocity>();
    let auth = AuthorityPlugin::new().with_max_velocity(100.0);
    app.add_plugin(plugin);
    // Canonical order: authority -> replication
    app.add_plugin(auth);
    app.add_plugin(rep);
    // Register the custom validator on top of the defaults.
    app.world
        .resource_mut::<ValidatorRegistry>()
        .register::<ReplicatedVelocity>();
    app.world
        .resource::<NetworkSession>()
        .start_server(addr(port))
        .expect("start server");
    app.run_once();
    app
}

#[test]
fn authority_clamped_value_replicates_not_raw() {
    let fabric = LoopbackFabric::new();
    let mut server = build_server_auth_rep(&fabric, 8030);
    let mut client = build_client_rep_velocity(&fabric, 8031);

    client
        .world
        .resource::<NetworkSession>()
        .connect(addr(8030))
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
            50
        ),
        "no connection"
    );

    let conn = *server
        .world
        .resource::<NetworkSession>()
        .connections()
        .first()
        .unwrap();

    // Spawn an owned entity with starting Velocity at zero.
    let server_entity = server.world.spawn();
    server.world.insert(server_entity, NetworkOwner(conn));
    server
        .world
        .insert(server_entity, ReplicatedVelocity::from_vec(Vec3::ZERO));

    // Tick once to seed the authority baseline and replicate Velocity(0).
    server.update();
    client.update();

    // Verify the client received the initial zero.
    let observed_initial = pump_until(
        &mut server,
        &mut client,
        |s, c| {
            mapped_client_entity(s, c, server_entity).is_some_and(|entity| {
                c.world
                    .get_component::<ReplicatedVelocity>(entity)
                    .is_some()
            })
        },
        50,
    );
    assert!(observed_initial, "client never received initial Velocity");
    let client_entity = mapped_client_entity(&server, &client, server_entity).unwrap();

    // Cheater: set Velocity to a magnitude WAY above max_velocity (100).
    server.world.insert(
        server_entity,
        ReplicatedVelocity::from_vec(Vec3::new(1000.0, 0.0, 0.0)),
    );
    // Drive enough ticks for: (a) authority to clamp in LateUpdate, (b)
    // replication to ship the clamped value.
    for _ in 0..20 {
        server.update();
        client.update();
    }

    // The server-side value is clamped.
    let server_v = server
        .world
        .get_component::<ReplicatedVelocity>(server_entity)
        .unwrap();
    let server_mag = server_v.vec().length();
    assert!(
        server_mag <= 100.001,
        "server-side velocity not clamped: |v|={server_mag}"
    );

    // And the client sees the CLAMPED value, not 1000.
    let client_v = client
        .world
        .get_component::<ReplicatedVelocity>(client_entity)
        .unwrap();
    let client_mag = client_v.vec().length();
    assert!(
        client_mag <= 100.001,
        "client-side velocity not clamped: |v|={client_mag} (must be the clamped server value)"
    );
    assert!(
        (client_v.vec().x - server_v.vec().x).abs() < 0.001,
        "client velocity {:?} should match server clamped {:?}",
        client_v.vec(),
        server_v.vec()
    );
}

// ---------------------------------------------------------------------------
// Test 4: prediction + replication via W6 bridge
// ---------------------------------------------------------------------------

#[test]
fn prediction_bridge_reconciles_from_replication() {
    // We construct a client that:
    //   - has ReplicationPlugin::client installed
    //   - has PredictionPlugin<PlayerState> installed
    //   - has PredictionReplicationBridge<PlayerState> installed
    //
    // The bridge takes the latest applied ReplicationMessage's effect on
    // Position and synthesizes ServerSnapshot<PlayerState> into the
    // prediction inbox. The reconcile system then drains it and snaps the
    // predicted state.

    let fabric = LoopbackFabric::new();
    let mut server = build_server_rep_position(&fabric, 8040);
    // Custom client builder.
    let mut client = {
        let mut app = App::new();
        let plugin = NetPlugin::new()
            .transport(TransportChoice::Loopback {
                fabric: fabric.clone(),
                local: addr(8041),
            })
            .same_thread();
        let rep = ReplicationPlugin::client(&plugin);
        rep.replicate::<Position>();
        // Wire prediction's PredictionInputAck (server -> client) so the
        // bridge has somewhere to pull last_processed_input from. We
        // don't actually emit any from the server in this test — the
        // bridge falls back to InputSeq(0).
        let bridge_predicted_entity = Entity::new(0, 1);
        let bridge = PredictionReplicationBridge::<PlayerState>::new(
            bridge_predicted_entity,
            |world: &World, entity: Entity| -> Option<PlayerState> {
                let pos = world.get_component::<Position>(entity)?;
                Some(PlayerState {
                    x: pos.xyz[0] as i32,
                })
            },
        );
        let bridge = bridge.register_net(&plugin);
        // Prediction plugin: initial state, an input producer that
        // returns zero, and no server conn (we don't actually send
        // inputs in this test — we only verify reconciliation).
        let pred =
            PredictionPlugin::<PlayerState>::new(PlayerState { x: 0 }, || PlayerInput { dx: 0 })
                .fixed_dt(1.0 / 50.0)
                .register_net(&plugin);

        app.add_plugin(plugin);
        app.add_plugin(rep);
        app.add_plugin(pred);
        app.add_plugin(bridge);
        app.run_once();
        app
    };

    client
        .world
        .resource::<NetworkSession>()
        .connect(addr(8040))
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
            50
        ),
        "no connection"
    );

    // Bind the authoritative stable identity to the client's predicted entity
    // so the incoming spawn hydrates it instead of allocating another slot.
    let server_entity = server.world.spawn();
    server
        .world
        .insert(server_entity, Position::from_vec(Vec3::new(42.0, 0.0, 0.0)));
    let client_entity = client.world.spawn();
    assert_eq!(client_entity, Entity::new(0, 1));
    let client_peer = client.world.resource::<NetworkSession>().connections()[0];
    client
        .world
        .resource_mut::<NetworkEntityMappings>()
        .reserve(
            client_peer,
            NetworkEntityId::new(1).unwrap(),
            client_entity,
            InboundEntityDomain::Components,
        )
        .unwrap();

    // Drive ticks. We expect:
    //  1. Replication ships Position(42).
    //  2. The fan-out fires, the bridge extracts PlayerState { x: 42 }.
    //  3. Reconcile sees a ServerSnapshot, snaps predicted state to x=42.
    let observed = pump_until(
        &mut server,
        &mut client,
        |_s, c| {
            c.world
                .get_resource::<PredictedState<PlayerState>>()
                .map(|st| st.current.x == 42)
                .unwrap_or(false)
        },
        50,
    );
    assert!(
        observed,
        "predicted state should have snapped to x=42 via the W6 bridge; got {:?}",
        client
            .world
            .get_resource::<PredictedState<PlayerState>>()
            .as_deref()
            .map(|state| &state.current)
    );

    // Mutate Position on the server and verify the bridge propagates.
    server
        .world
        .insert(server_entity, Position::from_vec(Vec3::new(77.0, 0.0, 0.0)));
    let observed_2 = pump_until(
        &mut server,
        &mut client,
        |_s, c| {
            c.world
                .get_resource::<PredictedState<PlayerState>>()
                .map(|st| st.current.x == 77)
                .unwrap_or(false)
        },
        50,
    );
    assert!(
        observed_2,
        "predicted state should have snapped to x=77 after server mutation; got {:?}",
        client
            .world
            .get_resource::<PredictedState<PlayerState>>()
            .as_deref()
            .map(|state| &state.current)
    );
}

//! Replication and interpolation read one wire stream on the same client.

use acacia_net::replication::ReplicationApplied;

use super::*;

fn build_client_rep_plus_interp(fabric: &LoopbackFabric, port: u16) -> App {
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(port),
        })
        .same_thread();
    // Both plugins on the client. Replication owns the inbox drain
    // (canonical drainer), interpolation reads from ReplicationApplied.
    let rep = ReplicationPlugin::client(&plugin);
    rep.replicate::<Position>();
    let interp = InterpolationPlugin::new();
    interp.interpolate::<Position>();
    app.add_plugin(plugin);
    app.add_plugin(rep);
    app.add_plugin(interp);
    app.run_once();
    app
}

#[test]
fn replication_plus_interpolation_coexist_via_fanout() {
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 8020);
    let mut client = build_client_rep_plus_interp(&fabric, 8021);

    client.world.resource::<NetSession>().connect(addr(8020)).unwrap();
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, _c| !s.world.resource::<NetSession>().connections().is_empty(),
            50
        ),
        "no connection"
    );

    let server_entity = server.world.spawn();
    server.world.insert(server_entity, Position::from_vec(Vec3::ZERO));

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
                let buf_has = c.world.resource::<SnapshotBuffer<Position>>().newest(entity).is_some();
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
    let initial_x = client.world.get_component::<Position>(client_entity).unwrap().xyz[0];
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

#[test]
fn interpolation_disconnect_resets_render_clock_with_fanout() {
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 8060);
    let mut client = build_client_rep_plus_interp(&fabric, 8061);

    client.world.resource::<NetSession>().connect(addr(8060)).unwrap();
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, _c| !s.world.resource::<NetSession>().connections().is_empty(),
            50
        ),
        "no connection"
    );
    let conn = *client.world.resource::<NetSession>().connections().first().unwrap();

    let server_entity = server.world.spawn();
    server
        .world
        .insert(server_entity, Position::from_vec(Vec3::new(5.0, 0.0, 0.0)));

    assert!(
        pump_until(
            &mut server,
            &mut client,
            |_s, c| c.world.resource::<RenderClock>().latest_server_tick > 0,
            50
        ),
        "RenderClock should advance via the W6 fan-out path"
    );

    // Synthesize disconnect locally on the client.
    client.world.send_event(acacia_net::NetEvent::Disconnected {
        conn,
        reason: acacia_net::DisconnectReason::LocalClose,
    });
    client.update();
    client.update();

    let rc = client.world.resource::<RenderClock>();
    assert_eq!(rc.latest_server_tick, 0, "RenderClock should reset on disconnect");
}

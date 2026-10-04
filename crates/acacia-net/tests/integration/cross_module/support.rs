use super::*;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

pub(super) fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

/// Tick both apps until a condition holds.
pub(super) fn pump_until(
    a: &mut App,
    b: &mut App,
    mut cond: impl FnMut(&App, &App) -> bool,
    max_iters: usize,
) -> bool {
    for _ in 0..max_iters {
        a.update();
        b.update();
        if cond(a, b) {
            return true;
        }
    }
    false
}

pub(super) fn mapped_client_entity(
    server: &App,
    client: &App,
    server_entity: Entity,
) -> Option<Entity> {
    let network_id = server
        .world
        .resource::<NetworkEntityRegistry>()
        .id_for(server_entity)?;
    let peer = client
        .world
        .resource::<NetworkSession>()
        .connections()
        .into_iter()
        .next()?;
    client
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(peer, network_id)
}

pub(super) fn build_server_rep_position(fabric: &LoopbackFabric, port: u16) -> App {
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(port),
        })
        .same_thread();
    let rep = ReplicationPlugin::server(&plugin);
    rep.replicate::<Position>();
    app.add_plugin(plugin);
    app.add_plugin(rep);
    app.world
        .resource::<NetworkSession>()
        .start_server(addr(port))
        .expect("start server");
    app.run_once();
    app
}

pub(super) fn build_client_rep_plus_interp(fabric: &LoopbackFabric, port: u16) -> App {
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

pub(super) fn build_client_rep_velocity(fabric: &LoopbackFabric, port: u16) -> App {
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(port),
        })
        .same_thread();
    let rep = ReplicationPlugin::client(&plugin);
    rep.replicate::<ReplicatedVelocity>();
    app.add_plugin(plugin);
    app.add_plugin(rep);
    app.run_once();
    app
}

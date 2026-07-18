use super::*;

// ---------------------------------------------------------------------------
// 3) End-to-end integration test.
//
//    Server: spawn entity with Health(100, 100), then mutate Health.current
//            to 50. NetSync ships a delta.
//    Client: receives a stable network identity, creates a local entity,
//            and eventually observes Health.current == 50.0.
// ---------------------------------------------------------------------------

pub(super) fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

pub(super) fn make_server(fabric: &LoopbackFabric, port: u16) -> App {
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(port),
        })
        .same_thread();
    let rep = ReplicationPlugin::server(&plugin);
    rep.replicate::<Health>();
    rep.replicate::<SecondaryState>();
    app.add_plugin(plugin);
    app.add_plugin(rep);
    app.world
        .resource::<NetworkSession>()
        .start_server(addr(port))
        .expect("start server");
    app.run_once();
    app
}

pub(super) fn make_client(fabric: &LoopbackFabric, port: u16) -> App {
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(port),
        })
        .same_thread();
    let rep = ReplicationPlugin::client(&plugin);
    rep.replicate::<Health>();
    rep.replicate::<SecondaryState>();
    app.add_plugin(plugin);
    app.add_plugin(rep);
    app.run_once();
    app
}

/// Tick both apps until the closure returns true or we run out of attempts.
pub(super) fn pump_until(
    server: &mut App,
    client: &mut App,
    mut cond: impl FnMut(&App, &App) -> bool,
    max_iters: usize,
) -> bool {
    for _ in 0..max_iters {
        server.update();
        client.update();
        if cond(server, client) {
            return true;
        }
    }
    false
}

fn count_replication_traffic(world: &mut World) {
    let (entries, full_entries, max_entries_per_message) = {
        let applied = world.resource::<ReplicationApplied>();
        let entries: usize = applied
            .iter()
            .map(|message| message.message.entries.len())
            .sum();
        let full_entries = applied
            .iter()
            .flat_map(|message| &message.message.entries)
            .filter(|entry| entry.full)
            .count();
        let max_entries_per_message = applied
            .iter()
            .map(|message| message.message.entries.len())
            .max()
            .unwrap_or(0);
        (entries, full_entries, max_entries_per_message)
    };
    let traffic = world.resource_mut::<ReplicationTraffic>();
    traffic.entries += entries;
    traffic.full_entries += full_entries;
    traffic.max_entries_per_message = traffic.max_entries_per_message.max(max_entries_per_message);
}

pub(super) fn instrument_replication_traffic(client: &mut App) {
    client.world.insert_resource(ReplicationTraffic::default());
    client.add_exclusive_system_to_set(
        Phase::Update,
        "replication_traffic",
        count_replication_traffic,
    );
    client
        .schedule
        .configure_set_order(Phase::Update, "net_sync", "replication_traffic");
}

pub(super) fn mapped_client_entity(
    server: &App,
    client: &App,
    server_entity: acacia_core::Entity,
) -> Option<acacia_core::Entity> {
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

use super::*;
use acacia_app::App;
use acacia_net::replication::{EcsIrReplicationPlugin, EcsIrReplicationStatus};

fn app(world: World, role: ReplicationBridgeRole) -> App {
    let mut app = App::new();
    app.world = world;
    app.add_plugin(EcsIrReplicationPlugin);
    let bridge = app.world.resource::<ReplicationBridgeSession>();
    bridge.transition(role, 1).unwrap();
    bridge.connect_peer(PEER).unwrap();
    drop(bridge);
    app
}

fn transfer(source: &App, target: &App) {
    let source = source.world.resource::<ReplicationBridgeSession>();
    let target = target.world.resource::<ReplicationBridgeSession>();
    while let Some(length) = source.next_outbound_len().unwrap() {
        let mut bytes = vec![0; length];
        let lease = source.lease_outbound_into(&mut bytes).unwrap().unwrap();
        target.push_inbound(lease.peer, &bytes).unwrap();
        source.complete_outbound(lease.id, true).unwrap();
    }
}

#[test]
fn readiness_waits_for_native_attachment_and_hydrated_awake_state() {
    let mut source = Fixture::new(false);
    source.spawn(93, false);
    let target = Fixture::new(false);
    let mut server = app(source.world, ReplicationBridgeRole::Server);
    let mut client = app(target.world, ReplicationBridgeRole::Client);
    server.update();
    transfer(&server, &client);
    client.update();
    transfer(&client, &server);
    server.update();
    transfer(&server, &client);
    client.update();
    assert!(
        !client
            .world
            .resource::<EcsIrReplicationStatus>()
            .peer_ready(PEER)
    );
    transfer(&client, &server);
    server.update();
    assert!(
        !server
            .world
            .resource::<EcsIrReplicationStatus>()
            .peer_ready(PEER)
    );
    let report = attach_pending_native_scripts(&mut client.world, &target.registry);
    assert_eq!(report.attached, 1);
    assert!(report.failures.is_empty());
    let replica = client.world.resource::<NetworkEntityMappings>().pairs(PEER)[0].1;
    assert_eq!(
        read_component::<Player>(
            WorldAccess::from_shared(&client.world),
            replica,
            target.component
        )
        .unwrap()
        .awake_health,
        93
    );
    client.update();
    assert!(
        client
            .world
            .resource::<EcsIrReplicationStatus>()
            .peer_ready(PEER)
    );
    transfer(&client, &server);
    server.update();
    assert!(
        server
            .world
            .resource::<EcsIrReplicationStatus>()
            .peer_ready(PEER)
    );
}

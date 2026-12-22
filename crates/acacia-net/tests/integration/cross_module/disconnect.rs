use acacia_net::replication::{
    EcsIrReplicationStatus, EcsIrServerReplication, NetworkEntityMappings, ReplicationBridgeSession,
};
use acacia_net::{NetSession, ValidationBaseline, Velocity};

use super::*;

const VIEW_RADIUS: f32 = 10_000.0;

#[test]
fn disconnect_cascade_drops_per_module_state() {
    let mut session = ScriptSession::connect(
        |server| {
            server.add_plugin(AuthorityPlugin::new());
            server.add_plugin(InterestPlugin::new(InterestTracker::new(InterestConfig::new(
                VIEW_RADIUS,
            ))));
        },
        |_| {},
    );
    let conn = session.conn;

    let entity = session.server.spawn(100);
    let world = &mut session.server.app.world;
    world.insert(entity, NetworkOwner(conn));
    world.insert(entity, Velocity::new(Vec3::splat(1.0)));
    world.set_view(conn, Vec3::ZERO, VIEW_RADIUS).unwrap();
    world.track(entity, Vec3::ZERO, NetworkVisibility::Spatial).unwrap();
    assert!(
        session.pump_until(|session| session.replica(entity).is_some()),
        "the owned entity never reached the client"
    );
    let replica = session.replica(entity).unwrap();

    let world = &session.server.app.world;
    assert!(
        world
            .resource::<EcsIrServerReplication>()
            .last_retained_sequence(conn)
            .is_some()
    );
    assert!(world.resource::<InterestTracker>().has_client(conn));
    assert!(!world.resource::<ValidationBaseline>().is_empty());

    session
        .client
        .app
        .world
        .resource::<NetSession>()
        .disconnect(session.upstream)
        .unwrap();
    assert!(
        session.pump_until(|session| {
            let world = &session.server.app.world;
            world.resource::<NetSession>().connections().is_empty()
                && world.resource::<EcsIrServerReplication>().peer_count() == 0
        }),
        "the server kept replication state for the departed client"
    );

    // The validation baseline is not checked: the entity keeps its owner, so the validation pass can
    // seed it again after the cleanup. `validation_baseline_disconnect_cleanup` runs its handler alone.
    let world = &session.server.app.world;
    assert!(!world.resource::<InterestTracker>().has_client(conn));
    assert!(world.resource::<ReplicationBridgeSession>().peers().is_empty());
    let status = world.resource::<EcsIrReplicationStatus>();
    assert!(!status.peer_ready(conn));
    assert_eq!(status.connected_peers(), 0);
    assert!(session.client.app.world.resource::<NetworkEntityMappings>().is_empty());
    assert!(!session.client.app.world.is_alive(replica));
}

use super::*;
use acacia_net::replication::{EcsIrReplicationStatus, NetworkClock, NetworkScriptExt};
use acacia_script_rs::access::{EventAccessRegistry, ResourceAccessRegistry};
use acacia_script_rs::ctx::ScriptSeams;
use acacia_scripting_core::time::TimeResource;

#[test]
fn rust_scripts_read_the_authority_clock_through_registered_resources() {
    let mut fixture = Fixture::new(false);
    let entity = fixture.world.spawn();
    let bridge = bridge();
    fixture.world.insert_resource(bridge.clone());
    fixture.world.insert_resource(TimeResource {
        fixed_frame_count: u64::MAX,
        fixed_elapsed: 300.0,
        ..Default::default()
    });
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<ReplicationBridgeSession>();
    resources.register::<EcsIrReplicationStatus>();
    resources.register::<NetworkClock>();
    resources.register::<TimeResource>();
    let seams = ScriptSeams::new(Arc::new(resources), Arc::new(EventAccessRegistry::new()));
    let ctx = ScriptCtx::new(
        entity,
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(&fixture.world),
        &seams,
    );
    let time = ctx.network_time(ConnectionId(0)).unwrap();
    assert_eq!(time.server_tick, u64::MAX);
    assert_eq!(time.server_elapsed, 300.0);
    assert_eq!(time.estimated_server_elapsed(), 300.0);
    assert!(ctx.network_time(ConnectionId(99)).is_none());
    bridge
        .transition(ReplicationBridgeRole::Offline, 2)
        .unwrap();
    assert!(ctx.network_time(ConnectionId(0)).is_none());
}

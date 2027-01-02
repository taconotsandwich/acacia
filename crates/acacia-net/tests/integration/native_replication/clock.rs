use super::*;
use acacia_app::Time;
use acacia_app::engine::TimeState;
use acacia_net::engine::connection_id;
use acacia_net::replication::{NetworkClock, NetworkScriptExt, ReplicationStatus};
use acacia_script_host::ctx::ScriptSeams;
use acacia_script_host::{access::EventAccessRegistry, access::ResourceAccessRegistry};

#[test]
fn rust_scripts_read_the_authority_clock_through_registered_resources() {
    let mut fixture = Fixture::new(false);
    let entity = fixture.world.spawn();
    let bridge = bridge();
    fixture.world.insert_resource(bridge.clone());
    let mut time = acacia_app::engine::TimeState::new().into_time();
    let state = TimeState::of_mut(&mut time);
    state.set_fixed_tick_count(u64::MAX);
    state.set_fixed_elapsed_secs(300.0);
    fixture.world.insert_resource(time);
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<ReplicationBridgeSession>();
    resources.register::<ReplicationStatus>();
    resources.register::<NetworkClock>();
    resources.register::<Time>();
    let seams = ScriptSeams::new(Arc::new(resources), Arc::new(EventAccessRegistry::new()));
    let ctx = acacia_script_host::engine::new_script_ctx(
        entity,
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(&fixture.world),
        &seams,
    );
    let time = ctx.network_time(connection_id(0)).unwrap();
    assert_eq!(time.server_tick, u64::MAX);
    assert_eq!(time.server_elapsed, 300.0);
    assert_eq!(time.estimated_server_elapsed(), 300.0);
    assert!(ctx.network_time(connection_id(99)).is_none());
    bridge.transition(SessionRole::Offline, 2).unwrap();
    assert!(ctx.network_time(connection_id(0)).is_none());
}

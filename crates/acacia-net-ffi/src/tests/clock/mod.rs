use super::*;
use acacia_app::engine::TimeState;
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_net::core::net::SessionRole;
use acacia_net::replication::ReplicationBridgeSession;
use acacia_scripting_core::{error_buffer::peek_last_error, ffi::world_ptr::enter_world};

fn time_sample() -> FfiNetworkTime {
    let mut sample = FfiNetworkTime::default();
    assert_eq!(acacia_net_time(0, Out::from(&mut sample)), 0);
    sample
}

#[test]
fn clock_ffi_reports_availability_and_authoritative_fixed_time() {
    assert_eq!(std::mem::size_of::<FfiNetworkTime>(), 48);
    let mut world = World::new();
    let bridge = ReplicationBridgeSession::new();
    bridge.transition(SessionRole::Server, 1).unwrap();
    world.insert_resource(bridge.clone());
    let mut time = acacia_app::engine::TimeState::new().into_time();
    let state = TimeState::of_mut(&mut time);
    state.set_fixed_tick_count(u64::MAX);
    state.set_fixed_elapsed_secs(12.5);
    world.insert_resource(time);
    enter_world(&mut world, |_| {
        let sample = time_sample();
        assert_eq!(sample.valid, 1);
        assert_eq!(sample.server_tick, u64::MAX);
        assert_eq!(sample.server_elapsed, 12.5);
        bridge.transition(SessionRole::Offline, 2).unwrap();
        let sample = time_sample();
        assert_eq!(sample.valid, 0);
        assert_eq!(sample.server_tick, 0);
        assert_ne!(acacia_net_time(0, Out::null()), 0);
        assert_eq!(peek_last_error(), "out_time: null pointer");
    })
    .expect("no world is bound");
}

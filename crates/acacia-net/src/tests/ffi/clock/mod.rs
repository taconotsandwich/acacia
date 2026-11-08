use super::*;
use crate::replication::{ReplicationBridgeRole, ReplicationBridgeSession};
use acacia_ecs::World;
use acacia_scripting_core::{ffi::world_ptr::enter_world, time::TimeResource};

#[test]
fn clock_ffi_reports_availability_and_authoritative_fixed_time() {
    assert_eq!(std::mem::size_of::<FfiNetworkTime>(), 48);
    let mut world = World::new();
    let bridge = ReplicationBridgeSession::new();
    bridge.transition(ReplicationBridgeRole::Server, 1).unwrap();
    world.insert_resource(bridge.clone());
    world.insert_resource(TimeResource {
        fixed_tick_count: u64::MAX,
        fixed_elapsed: 12.5,
        ..Default::default()
    });
    enter_world(&mut world, |_| {
        let mut sample = FfiNetworkTime::default();
        assert_eq!(unsafe { acacia_net_time(0, &mut sample) }, 0);
        assert_eq!(sample.valid, 1);
        assert_eq!(sample.server_tick, u64::MAX);
        assert_eq!(sample.server_elapsed, 12.5);
        bridge
            .transition(ReplicationBridgeRole::Offline, 2)
            .unwrap();
        assert_eq!(unsafe { acacia_net_time(0, &mut sample) }, 0);
        assert_eq!(sample.valid, 0);
        assert_eq!(sample.server_tick, 0);
        assert_ne!(unsafe { acacia_net_time(0, std::ptr::null_mut()) }, 0);
    })
    .expect("no world is bound");
}

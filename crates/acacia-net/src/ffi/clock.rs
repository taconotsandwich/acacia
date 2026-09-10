use acacia_scripting_core::{error_buffer::set_last_error, ffi::access::read_world};

use crate::core::net::ConnectionId;
use crate::replication::network_time;

use super::common::{status_invalid, status_ok, write_out};

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FfiNetworkTime {
    pub server_tick: u64,
    pub server_elapsed: f64,
    pub fixed_delta_time: f64,
    pub round_trip_time: f64,
    pub sample_age: f64,
    pub valid: u64,
}

/// Read the current authority clock; valid is zero until a fresh sample is available.
///
/// # Safety
/// `out_time` must be aligned and writable for one record. It is not retained.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_time(peer: u64, out_time: *mut FfiNetworkTime) -> u32 {
    if out_time.is_null() {
        return status_invalid("out_time is null");
    }
    let Some(sample) = read_world(|world| network_time(world, ConnectionId(peer))) else {
        set_last_error("world is unavailable");
        return super::net_status::WorldUnavailable;
    };
    let value = sample.map_or(FfiNetworkTime::default(), |time| FfiNetworkTime {
        server_tick: time.server_tick,
        server_elapsed: time.server_elapsed,
        fixed_delta_time: time.fixed_delta_time,
        round_trip_time: time.round_trip_time,
        sample_age: time.sample_age,
        valid: 1,
    });
    // SAFETY: The caller supplies one writable record; null was rejected above.
    unsafe { write_out(out_time, value) };
    status_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replication::{ReplicationBridgeRole, ReplicationBridgeSession};
    use acacia_ecs::World;
    use acacia_scripting_core::{ffi::world_ptr::enter_world_ptr, time::TimeResource};

    #[test]
    fn clock_ffi_reports_availability_and_authoritative_fixed_time() {
        assert_eq!(std::mem::size_of::<FfiNetworkTime>(), 48);
        let mut world = World::new();
        let bridge = ReplicationBridgeSession::new();
        bridge.transition(ReplicationBridgeRole::Server, 1).unwrap();
        world.insert_resource(bridge.clone());
        world.insert_resource(TimeResource {
            fixed_frame_count: u64::MAX,
            fixed_elapsed: 12.5,
            ..Default::default()
        });
        let _scope = enter_world_ptr(&mut world).unwrap();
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
    }
}

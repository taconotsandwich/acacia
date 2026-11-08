use acacia_scripting_core::abi::{Out, required};
use acacia_scripting_core::{error_buffer::set_last_error, ffi::access::read_world};

use crate::core::net::ConnectionId;
use crate::replication::network_time;

use super::support::{bad_arg, status_ok};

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
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_time(peer: u64, out_time: Out<'_, FfiNetworkTime>) -> u32 {
    let out_time = match required(out_time) {
        Ok(out) => out,
        Err(err) => return bad_arg("out_time", err),
    };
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
    out_time.write(value);
    status_ok()
}

#[cfg(test)]
#[path = "../tests/ffi/clock/mod.rs"]
mod tests;

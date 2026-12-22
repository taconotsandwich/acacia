use super::*;
use crate::net_status;
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

#[test]
fn acknowledging_input_outside_an_rpc_callback_is_refused() {
    assert_eq!(acacia_net_acknowledge_input(), net_status::WorldUnavailable);
    let mut world = World::new();
    let status = enter_world(&mut world, |_| acacia_net_acknowledge_input()).expect("no world is bound");
    assert_eq!(status, net_status::WorldUnavailable);
    assert_eq!(peek_last_error(), "script RPC requires the host callback command scope");
}

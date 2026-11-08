//! Managed teardown callbacks that re-enter the world while the despawn
//! observer is suspended inside them. Miri reports any host borrow of the
//! world that stays live across those crossings.

use super::*;

#[derive(Default)]
struct Reentries(u64);

impl Resource for Reentries {}

unsafe extern "C" fn reentrant_teardown_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: managed dispatch lends the callback one writable packet of
    // `packet_len` bytes for the duration of this call.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = PacketView::decode_request(packet)
        .expect("valid reverse request")
        .header();
    let reentered = world_ptr::with_world_mut(|world| world.resource_mut::<Reentries>().0 += 1);
    assert_eq!(
        reentered,
        Some(()),
        "the teardown callback must reach the despawning world"
    );
    packet.fill(0);
    PacketHeader {
        opcode: request.opcode,
        flags: PACKET_FLAG_RESPONSE,
        status: PacketStatus::Ok,
        used_bytes: PACKET_HEADER_BYTES as u32,
        required_bytes: PACKET_HEADER_BYTES as u32,
        record_count: 0,
        records_offset: 0,
        payload_offset: 0,
        payload_length: 0,
        request_id: request.request_id,
        transaction_id: 0,
        storage_epoch: request.storage_epoch,
    }
    .encode(packet)
    .expect("response header fits the request packet");
    u32::from(PacketStatus::Ok)
}

fn reentrant_world() -> (World, Entity) {
    reset_test_state(Behavior::Idle);
    let (mut world, entity, _) = setup_world();
    world.resource_mut::<ScriptDispatcher>().dispatch_packet = Some(reentrant_teardown_dispatch);
    world.insert_resource(Reentries::default());
    (world, entity)
}

fn assert_every_crossing_reentered(world: &World) {
    let crossings = world.resource::<ManagedDispatchState>().crossing_count();
    assert!(crossings > 0, "teardown must cross into managed code");
    assert_eq!(world.resource::<Reentries>().0, crossings);
}

#[test]
fn despawn_observer_callback_reenters_the_world() {
    let (mut world, entity) = reentrant_world();

    assert!(world.despawn(entity));

    assert_every_crossing_reentered(&world);
    assert!(!world.is_alive(entity));
}

#[test]
fn command_apply_callback_reenters_the_world() {
    let (mut world, entity) = reentrant_world();
    script_commands::push_command(CoreCommand::Despawn(entity));

    crate::systems::sequential::flush_script_commands(&mut world);

    assert_every_crossing_reentered(&world);
    assert!(!world.is_alive(entity));
}

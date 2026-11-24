//! A managed callback that re-enters the dispatching world through the
//! thread-local context while native dispatch is suspended inside it. Every
//! access must derive from the one borrow the context installed, so Miri
//! reports any host borrow that stays live across the crossing.

use acacia_ecs::{Resource, World};

use super::*;
use crate::dispatch::ScriptDispatcher;
use crate::managed_dispatch::{
    DispatchControlBatch, ManagedDispatchState, dispatch_controls, dispatch_phase,
};
use crate::script_packet::{
    DispatchPhaseEntry, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES, PHASE_ENTRY_FLAG_INVOKE,
    PacketHeader, PacketStatus, PacketView, ScriptDispatchControl, ScriptDispatchPhase,
    ScriptStorageEpoch,
};

#[derive(Default)]
struct Reentries(u64);

impl Resource for Reentries {}

unsafe extern "C" fn reentrant_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: managed dispatch lends the callback one writable packet of
    // `packet_len` bytes for the duration of this call.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = PacketView::decode_request(packet)
        .expect("valid reverse request")
        .header();
    let reentered = with_world_mut(|world| world.resource_mut::<Reentries>().0 += 1);
    assert_eq!(
        reentered,
        Some(()),
        "the callback must reach the dispatching world"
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

fn reentrant_world() -> World {
    crate::script_fatal::clear();
    let mut world = World::new();
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(reentrant_dispatch);
    world.insert_resource(dispatcher);
    world.insert_resource(ScriptStorageEpoch::default());
    world.insert_resource(ManagedDispatchState::default());
    world.insert_resource(Reentries::default());
    world
}

fn crossings(world: &World) -> (u64, u64) {
    (
        world.resource::<Reentries>().0,
        world.resource::<ManagedDispatchState>().crossing_count(),
    )
}

#[test]
fn phase_dispatch_callback_reenters_the_world() {
    let mut world = reentrant_world();
    let entry = DispatchPhaseEntry {
        gc_handle: 1,
        entity_bits: 2,
        script_type_id: 3,
        flags: PHASE_ENTRY_FLAG_INVOKE,
        fixed_blob: Default::default(),
    };

    let dispatched = enter_world(&mut world, |scope| {
        scope.with_mut(|world| dispatch_phase(world, ScriptDispatchPhase::Update, 0.0, &[entry]))
    });
    assert_eq!(dispatched, Some(true));

    assert_eq!(crossings(&world), (1, 1));
}

#[test]
fn control_dispatch_callback_reenters_the_world() {
    let mut world = reentrant_world();

    let dispatched = enter_world(&mut world, |scope| {
        scope.with_mut(|world| {
            dispatch_controls(
                world,
                &[DispatchControlBatch::Empty(
                    ScriptDispatchControl::PumpEvents,
                )],
            )
        })
    });
    assert_eq!(dispatched, Some(true));

    assert_eq!(crossings(&world), (1, 1));
}

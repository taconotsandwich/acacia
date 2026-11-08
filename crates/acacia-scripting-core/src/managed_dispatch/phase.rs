use acacia_ecs::World;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use crate::dispatch::ScriptDispatcher;
use crate::ffi::world_ptr::cross_world;
use crate::script_packet::{
    DispatchPhaseEntry, DispatchPhaseRecord, MAX_PHASE_ENTRIES, Opcode, PACKET_HEADER_BYTES,
    PacketBuilder, PacketView, ScriptDispatchPhase, WireRange, WireRecord,
};

use super::{
    ActiveDispatchScope, ManagedDispatchPoison, ManagedDispatchState, ReverseDispatchGate, align8,
    claim_storage_epoch,
    control::{clear_deferred_control_calls, drain_deferred_control_calls},
    invoke, poison_managed_dispatch,
};

pub fn dispatch_phase(
    world: &mut World,
    phase: ScriptDispatchPhase,
    delta_seconds: f32,
    entries: &[DispatchPhaseEntry],
) -> bool {
    let dispatched = dispatch_phase_unflushed(world, phase, delta_seconds, entries);
    dispatched && drain_deferred_control_calls(world)
}

pub fn dispatch_phase_unflushed(
    world: &mut World,
    phase: ScriptDispatchPhase,
    delta_seconds: f32,
    entries: &[DispatchPhaseEntry],
) -> bool {
    assert!(entries.len() <= MAX_PHASE_ENTRIES);
    if world.get_resource::<ManagedDispatchPoison>().is_some() {
        return false;
    }
    let Some(callback) = world
        .get_resource::<ScriptDispatcher>()
        .and_then(|dispatcher| dispatcher.dispatch_packet)
    else {
        return false;
    };
    let dispatch_gate = ReverseDispatchGate::enter();
    let storage_epoch = claim_storage_epoch(world);
    let mut state = world
        .remove_resource::<ManagedDispatchState>()
        .unwrap_or_default();
    let used_bytes = align8(
        PACKET_HEADER_BYTES
            .checked_add(DispatchPhaseRecord::SIZE)
            .expect("phase packet size overflow"),
    )
    .checked_add(
        entries
            .len()
            .checked_mul(DispatchPhaseEntry::SIZE)
            .expect("phase entry bytes overflow"),
    )
    .expect("phase packet size overflow");
    state.ensure_capacity(used_bytes);
    let request_id = state.next_request_serial();
    let dispatch_serial = state.next_dispatch_serial();
    let entries_offset = if entries.is_empty() {
        0
    } else {
        align8(PACKET_HEADER_BYTES + DispatchPhaseRecord::SIZE) as u32
    };
    let phase_record = DispatchPhaseRecord {
        phase,
        flags: 0,
        entries_offset,
        entry_count: u32::try_from(entries.len()).expect("phase entry count exceeds u32"),
        dispatch_serial,
        delta_seconds,
    };
    phase_record
        .validate_entries(entries)
        .expect("native constructed an invalid dispatch phase");
    let request_header = {
        let mut builder = PacketBuilder::new(&mut state.packet, Opcode::DispatchPhase, request_id)
            .expect("failed to allocate dispatch phase packet");
        let top = builder
            .append_records(&[phase_record], "dispatch phase")
            .expect("failed to encode dispatch phase");
        builder
            .set_top_level_records(top, 1)
            .expect("failed to set dispatch phase record");
        let encoded_entries = builder
            .append_records(entries, "dispatch phase entries")
            .expect("failed to encode dispatch phase entries");
        assert_eq!(encoded_entries.offset(), entries_offset);
        if !entries.is_empty() {
            builder.set_byte_payload(
                WireRange::bytes(
                    entries_offset,
                    u32::try_from(entries.len() * DispatchPhaseEntry::SIZE)
                        .expect("phase entry bytes exceed u32"),
                    "dispatch phase tail",
                )
                .expect("invalid dispatch phase tail"),
            );
        }
        builder.header_mut().storage_epoch = storage_epoch;
        let used = builder
            .finish()
            .expect("failed to finish dispatch phase packet");
        assert_eq!(used, used_bytes);
        PacketView::decode_request(&state.packet)
            .expect("native dispatch phase request is invalid")
            .header()
    };
    let active_dispatch = ActiveDispatchScope::enter(world, dispatch_serial);
    let result = catch_unwind(AssertUnwindSafe(|| {
        cross_world(world, || {
            invoke(callback, &mut state, request_header, storage_epoch)
        })
    }));
    active_dispatch.exit(world);
    world.insert_resource(state);
    drop(dispatch_gate);
    if let Err(payload) = result {
        clear_deferred_control_calls(world);
        poison_managed_dispatch(
            world,
            "managed phase dispatch panicked; the script session is poisoned".to_string(),
        );
        resume_unwind(payload);
    }
    true
}

use acacia_ecs::World;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use crate::dispatch::ScriptDispatcher;
use crate::script_packet::{
    DispatchAttachmentEntry, DispatchCollisionEntry, DispatchContactPoint2D,
    DispatchContactPoint3D, DispatchControlRecord, DispatchLifecycleEntry, DispatchTriggerEntry,
    RetirementIdentity, ScriptDispatchControl, WireRecord, MAX_COLLECTION_ELEMENTS,
    MAX_PHASE_ENTRIES, PACKET_HEADER_BYTES,
};

use super::{
    align8, claim_storage_epoch, control_packet::encode_request, invoke, ActiveDispatchScope,
    ActiveManagedDispatchSerial, DeferredDispatchControls, DispatchCollisionBatchEntry,
    DispatchControlBatch, ManagedDispatchState, ReverseDispatchGate,
};

pub fn dispatch_controls(world: &mut World, controls: &[DispatchControlBatch]) -> bool {
    let dispatched = dispatch_controls_unflushed(world, controls);
    if dispatched {
        flush_deferred_dispatch_controls(world);
    }
    dispatched
}

pub fn dispatch_controls_unflushed(world: &mut World, controls: &[DispatchControlBatch]) -> bool {
    dispatch_controls_once(world, controls)
}

pub fn flush_deferred_controls(world: &mut World) {
    flush_deferred_dispatch_controls(world);
}

pub fn abort_deferred_controls(world: &mut World) {
    world.remove_resource::<DeferredDispatchControls>();
}

pub fn dispatch_or_defer_controls(world: &mut World, controls: Vec<DispatchControlBatch>) -> bool {
    if controls.is_empty() {
        return false;
    }
    if world
        .get_resource::<ActiveManagedDispatchSerial>()
        .is_some()
    {
        if let Some(deferred) = world.get_resource_mut::<DeferredDispatchControls>() {
            deferred.controls.extend(controls);
        } else {
            world.insert_resource(DeferredDispatchControls { controls });
        }
        return true;
    }
    dispatch_controls(world, &controls)
}

pub(super) fn flush_deferred_dispatch_controls(world: &mut World) {
    loop {
        let Some(deferred) = world.remove_resource::<DeferredDispatchControls>() else {
            return;
        };
        if deferred.controls.is_empty() {
            return;
        }
        for controls in deferred.controls.chunks(MAX_PHASE_ENTRIES) {
            if !dispatch_controls_once(world, controls) {
                world.remove_resource::<DeferredDispatchControls>();
                return;
            }
        }
    }
}

fn dispatch_controls_once(world: &mut World, controls: &[DispatchControlBatch]) -> bool {
    if controls.is_empty() {
        return false;
    }
    assert!(controls.len() <= MAX_PHASE_ENTRIES);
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
    let dispatch_serial = state.next_dispatch_serial();
    let mut cursor = align8(
        PACKET_HEADER_BYTES
            .checked_add(
                controls
                    .len()
                    .checked_mul(DispatchControlRecord::SIZE)
                    .expect("control record bytes overflow"),
            )
            .expect("control packet size overflow"),
    );
    let mut records = Vec::with_capacity(controls.len());
    for control in controls {
        let (kind, count, entry_size, contact_size, contact_count, context_entity_bits) =
            control_layout(control);
        assert!(count <= MAX_PHASE_ENTRIES);
        let entries_offset = if count == 0 { 0 } else { cursor as u32 };
        if count != 0 {
            cursor = align8(
                cursor
                    .checked_add(
                        count
                            .checked_mul(entry_size)
                            .expect("control entry bytes overflow"),
                    )
                    .expect("control packet size overflow"),
            );
            cursor = align8(
                cursor
                    .checked_add(
                        contact_count
                            .checked_mul(contact_size)
                            .expect("dispatch contact bytes overflow"),
                    )
                    .expect("control packet size overflow"),
            );
        }
        records.push(DispatchControlRecord {
            control: kind,
            flags: 0,
            entries_offset,
            entry_count: u32::try_from(count).expect("control entry count exceeds u32"),
            dispatch_serial,
            context_entity_bits,
        });
    }
    let used_bytes = if records.iter().any(|record| record.entry_count != 0) {
        cursor
    } else {
        PACKET_HEADER_BYTES + controls.len() * DispatchControlRecord::SIZE
    };
    state.ensure_capacity(used_bytes);
    let request_id = state.next_request_serial();
    let request_header = encode_request(
        &mut state,
        controls,
        &records,
        request_id,
        storage_epoch,
        used_bytes,
    );
    let active_dispatch = ActiveDispatchScope::enter(world, dispatch_serial);
    let result = catch_unwind(AssertUnwindSafe(|| {
        invoke(callback, &mut state, request_header, storage_epoch)
    }));
    drop(active_dispatch);
    world.insert_resource(state);
    drop(dispatch_gate);
    if let Err(payload) = result {
        world.remove_resource::<DeferredDispatchControls>();
        resume_unwind(payload);
    }
    true
}

fn control_layout(
    control: &DispatchControlBatch,
) -> (ScriptDispatchControl, usize, usize, usize, usize, u64) {
    match control {
        DispatchControlBatch::Empty(kind) => {
            assert!(matches!(
                kind,
                ScriptDispatchControl::BeginFrame
                    | ScriptDispatchControl::EndFrame
                    | ScriptDispatchControl::PumpEvents
            ));
            (*kind, 0, 0, 0, 0, 0)
        }
        DispatchControlBatch::EntityDestroyed { entity_bits } => {
            assert_ne!(*entity_bits, 0);
            (
                ScriptDispatchControl::EntityDestroyed,
                0,
                0,
                0,
                0,
                *entity_bits,
            )
        }
        DispatchControlBatch::Lifecycle { control, entries } => {
            assert!(matches!(
                control,
                ScriptDispatchControl::Awake
                    | ScriptDispatchControl::Enable
                    | ScriptDispatchControl::Disable
                    | ScriptDispatchControl::Destroy
            ));
            assert!(!entries.is_empty());
            (
                *control,
                entries.len(),
                DispatchLifecycleEntry::SIZE,
                0,
                0,
                0,
            )
        }
        DispatchControlBatch::Attachments { entries } => {
            assert!(!entries.is_empty());
            (
                ScriptDispatchControl::BindAttachment,
                entries.len(),
                DispatchAttachmentEntry::SIZE,
                0,
                0,
                0,
            )
        }
        DispatchControlBatch::RetireReferences {
            context_entity_bits,
            entries,
        } => {
            assert!(!entries.is_empty());
            (
                ScriptDispatchControl::RetireReferences,
                entries.len(),
                RetirementIdentity::SIZE,
                0,
                0,
                *context_entity_bits,
            )
        }
        DispatchControlBatch::Collision3D { entries, contacts } => {
            validate_collision_batch(entries, contacts.len(), true);
            (
                ScriptDispatchControl::Collision3D,
                entries.len(),
                DispatchCollisionEntry::SIZE,
                DispatchContactPoint3D::SIZE,
                contacts.len(),
                0,
            )
        }
        DispatchControlBatch::Trigger3D { entries } => {
            assert!(!entries.is_empty());
            (
                ScriptDispatchControl::Trigger3D,
                entries.len(),
                DispatchTriggerEntry::SIZE,
                0,
                0,
                0,
            )
        }
        DispatchControlBatch::Collision2D { entries, contacts } => {
            validate_collision_batch(entries, contacts.len(), false);
            (
                ScriptDispatchControl::Collision2D,
                entries.len(),
                DispatchCollisionEntry::SIZE,
                DispatchContactPoint2D::SIZE,
                contacts.len(),
                0,
            )
        }
        DispatchControlBatch::Trigger2D { entries } => {
            assert!(!entries.is_empty());
            (
                ScriptDispatchControl::Trigger2D,
                entries.len(),
                DispatchTriggerEntry::SIZE,
                0,
                0,
                0,
            )
        }
    }
}

fn validate_collision_batch(
    entries: &[DispatchCollisionBatchEntry],
    contacts_len: usize,
    require_zero_impulse1: bool,
) {
    assert!(!entries.is_empty());
    assert!(entries.len() <= MAX_PHASE_ENTRIES);
    assert!(contacts_len <= MAX_COLLECTION_ELEMENTS);
    let expected_contacts = entries.iter().fold(0usize, |total, entry| {
        if require_zero_impulse1 {
            assert_eq!(entry.impulse1.to_bits(), 0);
        }
        total
            .checked_add(entry.contacts_count as usize)
            .expect("dispatch collision contact count overflow")
    });
    assert_eq!(expected_contacts, contacts_len);
}

use acacia_ecs::World;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use crate::dispatch::ScriptDispatcher;
use crate::ffi::world_ptr::cross_world;
use crate::script_packet::{
    DispatchAttachmentEntry, DispatchCollisionEntry, DispatchContactPoint2D,
    DispatchContactPoint3D, DispatchControlRecord, DispatchLifecycleEntry, DispatchTriggerEntry,
    MAX_COLLECTION_ELEMENTS, MAX_PHASE_ENTRIES, PACKET_HEADER_BYTES, RetirementIdentity,
    ScriptDispatchControl, WireRecord,
};

use super::{
    ActiveDispatchScope, ActiveManagedDispatchSerial, DeferredControlCompletion,
    DeferredManagedControlCall, DeferredManagedControlCalls, DispatchCollisionBatchEntry,
    DispatchControlBatch, MAX_DEFERRED_CONTROL_CALLS, ManagedDispatchPoison, ManagedDispatchState,
    ReverseDispatchGate, align8, claim_storage_epoch, control_packet::encode_request, invoke,
    poison_managed_dispatch,
};

pub fn dispatch_controls(world: &mut World, controls: &[DispatchControlBatch]) -> bool {
    dispatch_controls_owned(world, controls.to_vec(), None, true)
}

pub fn dispatch_controls_unflushed(world: &mut World, controls: &[DispatchControlBatch]) -> bool {
    dispatch_controls_owned(world, controls.to_vec(), None, false)
}

pub fn dispatch_controls_then(
    world: &mut World,
    controls: Vec<DispatchControlBatch>,
    completion: impl FnOnce(&mut World) + Send + Sync + 'static,
) -> bool {
    assert!(controls.iter().any(|control| {
        matches!(
            control,
            DispatchControlBatch::Lifecycle {
                control: ScriptDispatchControl::Destroy,
                ..
            }
        )
    }));
    dispatch_controls_owned(world, controls, Some(Box::new(completion)), true)
}

pub fn flush_deferred_controls(world: &mut World) {
    drain_deferred_control_calls(world);
}

pub fn abort_deferred_controls(world: &mut World) {
    clear_deferred_control_calls(world);
}

pub fn dispatch_or_defer_controls(world: &mut World, controls: Vec<DispatchControlBatch>) -> bool {
    dispatch_controls_owned(world, controls, None, true)
}

fn dispatch_controls_owned(
    world: &mut World,
    controls: Vec<DispatchControlBatch>,
    completion: Option<DeferredControlCompletion>,
    drain_after: bool,
) -> bool {
    if controls.is_empty() {
        return false;
    }
    assert!(controls.len() <= MAX_PHASE_ENTRIES);
    if world.get_resource::<ManagedDispatchPoison>().is_some() {
        return false;
    }
    let (controls, mut completion) =
        match defer_controls_during_active_dispatch(world, controls, completion) {
            DeferredControlDecision::DispatchNow {
                controls,
                completion,
            } => (controls, completion),
            DeferredControlDecision::Accepted => return true,
            DeferredControlDecision::Rejected => return false,
        };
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
    for control in &controls {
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
        &controls,
        &records,
        request_id,
        storage_epoch,
        used_bytes,
    );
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
        drop(completion.take());
        clear_deferred_control_calls(world);
        poison_managed_dispatch(
            world,
            "managed control dispatch panicked; the script session is poisoned".to_string(),
        );
        resume_unwind(payload);
    }
    if let Some(completion) = completion.take() {
        let result = catch_unwind(AssertUnwindSafe(|| completion(world)));
        if let Err(payload) = result {
            clear_deferred_control_calls(world);
            poison_managed_dispatch(
                world,
                "managed control completion panicked; the script session is poisoned".to_string(),
            );
            resume_unwind(payload);
        }
    }
    !drain_after || drain_deferred_control_calls(world)
}

enum DeferredControlDecision {
    DispatchNow {
        controls: Vec<DispatchControlBatch>,
        completion: Option<DeferredControlCompletion>,
    },
    Accepted,
    Rejected,
}

fn defer_controls_during_active_dispatch(
    world: &mut World,
    controls: Vec<DispatchControlBatch>,
    completion: Option<DeferredControlCompletion>,
) -> DeferredControlDecision {
    if world
        .get_resource::<ActiveManagedDispatchSerial>()
        .is_none()
    {
        return DeferredControlDecision::DispatchNow {
            controls,
            completion,
        };
    }
    if world
        .get_resource::<DeferredManagedControlCalls>()
        .is_some_and(|queue| queue.failure.is_some())
    {
        return DeferredControlDecision::Rejected;
    }
    let mut queue = world
        .remove_resource::<DeferredManagedControlCalls>()
        .unwrap_or_default();
    let accepted_calls = queue.accepted_calls.checked_add(1);
    let call_work_items = deferred_control_work_items(&controls);
    let accepted_work_items =
        call_work_items.and_then(|work_items| queue.accepted_work_items.checked_add(work_items));
    if accepted_calls.is_none_or(|count| count > MAX_DEFERRED_CONTROL_CALLS)
        || accepted_work_items.is_none_or(|count| count > MAX_PHASE_ENTRIES)
    {
        queue.failure = Some(format!(
            "managed lifecycle control queue exceeded its per-dispatch budget of {MAX_DEFERRED_CONTROL_CALLS} calls and {MAX_PHASE_ENTRIES} control work items"
        ));
        drop(controls);
        drop(completion);
        world.insert_resource(queue);
        return DeferredControlDecision::Rejected;
    }
    queue.accepted_calls = accepted_calls.expect("checked above");
    queue.accepted_work_items = accepted_work_items.expect("checked above");
    queue.calls.push_back(DeferredManagedControlCall {
        controls,
        completion,
    });
    world.insert_resource(queue);
    DeferredControlDecision::Accepted
}

fn deferred_control_work_items(controls: &[DispatchControlBatch]) -> Option<usize> {
    controls.iter().try_fold(controls.len(), |total, control| {
        let payload_items = match control {
            DispatchControlBatch::Method { payload, .. } => 1 + payload.len().div_ceil(8),
            DispatchControlBatch::Empty(_) | DispatchControlBatch::EntityDestroyed { .. } => 0,
            DispatchControlBatch::Lifecycle { entries, .. } => entries.len(),
            DispatchControlBatch::Attachments { entries } => entries.len(),
            DispatchControlBatch::RetireReferences { entries, .. } => entries.len(),
            DispatchControlBatch::Collision3D { entries, contacts } => {
                entries.len().checked_add(contacts.len())?
            }
            DispatchControlBatch::Collision2D { entries, contacts } => {
                entries.len().checked_add(contacts.len())?
            }
            DispatchControlBatch::Trigger3D { entries }
            | DispatchControlBatch::Trigger2D { entries } => entries.len(),
        };
        total.checked_add(payload_items)
    })
}

pub(super) fn clear_deferred_control_calls(world: &mut World) {
    if let Some(queue) = world.get_resource_mut::<DeferredManagedControlCalls>() {
        queue.calls.clear();
        queue.draining = false;
        queue.accepted_calls = 0;
        queue.accepted_work_items = 0;
        queue.failure = None;
    }
}

pub(super) fn drain_deferred_control_calls(world: &mut World) -> bool {
    let Some(queue) = world.get_resource_mut::<DeferredManagedControlCalls>() else {
        return true;
    };
    if queue.draining {
        return queue.failure.is_none();
    }
    if queue.calls.is_empty() && queue.failure.is_none() {
        queue.accepted_calls = 0;
        queue.accepted_work_items = 0;
        return true;
    }
    queue.draining = true;

    let drained = catch_unwind(AssertUnwindSafe(|| {
        loop {
            if world
                .get_resource::<DeferredManagedControlCalls>()
                .is_some_and(|queue| queue.failure.is_some())
            {
                break;
            }
            let next = world
                .get_resource_mut::<DeferredManagedControlCalls>()
                .and_then(|queue| queue.calls.pop_front());
            let Some(call) = next else {
                break;
            };
            if !dispatch_controls_owned(world, call.controls, call.completion, false) {
                let queue = world
                    .get_resource_mut::<DeferredManagedControlCalls>()
                    .expect("deferred managed control queue disappeared while draining");
                if queue.failure.is_none() {
                    queue.failure = Some(
                        "deferred managed lifecycle control dispatch was rejected".to_string(),
                    );
                }
                break;
            }
        }
        world
            .get_resource_mut::<DeferredManagedControlCalls>()
            .expect("deferred managed control queue disappeared while draining")
            .failure
            .take()
    }));
    let failure = match drained {
        Ok(failure) => failure,
        Err(payload) => {
            clear_deferred_control_calls(world);
            poison_managed_dispatch(
                world,
                "deferred managed control drain panicked; the script session is poisoned"
                    .to_string(),
            );
            resume_unwind(payload);
        }
    };
    if let Some(message) = failure {
        clear_deferred_control_calls(world);
        poison_managed_dispatch(world, message);
        false
    } else {
        clear_deferred_control_calls(world);
        true
    }
}

fn control_layout(
    control: &DispatchControlBatch,
) -> (ScriptDispatchControl, usize, usize, usize, usize, u64) {
    match control {
        DispatchControlBatch::Method { payload, .. } => (
            ScriptDispatchControl::InvokeMethod,
            1,
            crate::script_packet::DispatchMethodEntry::SIZE,
            1,
            payload.len(),
            0,
        ),
        DispatchControlBatch::Empty(kind) => {
            assert!(matches!(
                kind,
                ScriptDispatchControl::BeginFrame
                    | ScriptDispatchControl::EndFrame
                    | ScriptDispatchControl::PumpEvents
                    | ScriptDispatchControl::InputFixedStep
                    | ScriptDispatchControl::InputProviders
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
                    | ScriptDispatchControl::ApplicationQuit
                    | ScriptDispatchControl::ApplicationFocusGained
                    | ScriptDispatchControl::ApplicationFocusLost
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

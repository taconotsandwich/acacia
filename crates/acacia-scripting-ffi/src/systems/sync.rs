use acacia_ecs::world::World;
use acacia_scripting_core::dispatch::{OnSyncFromEcsFn, OnSyncToEcsFn, ScriptDispatcher};

use super::slots::{collect_sorted_slots, SlotSnapshot};

// ---------------------------------------------------------------------------
// Three-phase dispatch: ScriptSyncIn -> ScriptDispatch -> ScriptSyncOut
// ---------------------------------------------------------------------------

/// **ScriptSyncIn**: Batch-copy all field blobs from ECS to C# managed fields
/// for every enabled, started script. Must be called before `dispatch_*`.
pub fn sync_all_from_ecs(world: &mut World) {
    let on_sync_from_ecs = world.resource::<ScriptDispatcher>().on_sync_from_ecs;
    let slots = collect_sorted_slots(world);
    sync_all_from_ecs_slots(world, &slots, on_sync_from_ecs);
}

pub(super) fn sync_all_from_ecs_slots(
    world: &mut World,
    slots: &[SlotSnapshot],
    on_sync_from_ecs: Option<OnSyncFromEcsFn>,
) {
    for s in slots {
        if s.enabled != 0 && s.started != 0 {
            sync_one_from_ecs(world, s, on_sync_from_ecs);
        }
    }
}

/// **ScriptSyncOut**: Batch-copy all field blobs from C# managed fields back
/// to ECS for every enabled, started script. Must be called after `dispatch_*`.
pub fn sync_all_to_ecs(world: &mut World) {
    let on_sync_to_ecs = world.resource::<ScriptDispatcher>().on_sync_to_ecs;
    let slots = collect_sorted_slots(world);
    sync_all_to_ecs_slots(world, &slots, on_sync_to_ecs);
}

pub(super) fn sync_all_to_ecs_slots(
    world: &mut World,
    slots: &[SlotSnapshot],
    on_sync_to_ecs: Option<OnSyncToEcsFn>,
) {
    for s in slots {
        if s.enabled != 0 && s.started != 0 {
            sync_one_to_ecs(world, s, on_sync_to_ecs);
        }
    }
}

/// Sync ECS field blob -> managed fields for a single slot.
///
/// Invokes the C# `OnSyncFromEcs` callback so managed serialized fields read
/// the user-field blob.
fn sync_one_from_ecs(
    world: &mut World,
    s: &SlotSnapshot,
    on_sync_from_ecs: Option<OnSyncFromEcsFn>,
) {
    if let Some(blob_cid) = s.field_blob_component_id {
        unsafe {
            if let Some(ptr) = world.get_component_ptr_mut_by_id(s.entity, blob_cid) {
                if let Some(sync_fn) = on_sync_from_ecs {
                    sync_fn(s.gc_handle, ptr, s.field_blob_size);
                }
            }
        }
    }
}

/// Sync managed fields -> ECS field blob for a single slot.
///
/// Invokes the C# `OnSyncToEcs` callback so managed serialized field writes
/// land in the user-field blob.
fn sync_one_to_ecs(world: &mut World, s: &SlotSnapshot, on_sync_to_ecs: Option<OnSyncToEcsFn>) {
    if let Some(blob_cid) = s.field_blob_component_id {
        unsafe {
            if let Some(ptr) = world.get_component_ptr_mut_by_id(s.entity, blob_cid) {
                if let Some(sync_fn) = on_sync_to_ecs {
                    sync_fn(s.gc_handle, ptr, s.field_blob_size);
                }
            }
        }
    }
}

/// Raw-pointer variant of `sync_one_from_ecs` for parallel dispatch.
///
/// # Safety
///
/// `world_raw` must point to a valid `World`. No other thread may access the
/// same entity's components concurrently.
pub(super) unsafe fn sync_one_from_ecs_raw(
    world_raw: *mut World,
    s: &SlotSnapshot,
    on_sync_from_ecs: Option<OnSyncFromEcsFn>,
) {
    if let Some(blob_cid) = s.field_blob_component_id {
        let world = &mut *world_raw;
        if let Some(ptr) = world.get_component_ptr_mut_by_id(s.entity, blob_cid) {
            if let Some(sync_fn) = on_sync_from_ecs {
                sync_fn(s.gc_handle, ptr, s.field_blob_size);
            }
        }
    }
}

/// Raw-pointer variant of `sync_one_to_ecs` for parallel dispatch.
///
/// # Safety
///
/// `world_raw` must point to a valid `World`. No other thread may access the
/// same entity's components concurrently.
pub(super) unsafe fn sync_one_to_ecs_raw(
    world_raw: *mut World,
    s: &SlotSnapshot,
    on_sync_to_ecs: Option<OnSyncToEcsFn>,
) {
    if let Some(blob_cid) = s.field_blob_component_id {
        let world = &mut *world_raw;
        if let Some(ptr) = world.get_component_ptr_mut_by_id(s.entity, blob_cid) {
            if let Some(sync_fn) = on_sync_to_ecs {
                sync_fn(s.gc_handle, ptr, s.field_blob_size);
            }
        }
    }
}

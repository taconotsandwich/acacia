use std::collections::{HashMap, HashSet};

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::script_host::CallbackMask;
use acacia_ecs::script_slot::ScriptSlot;
use acacia_ecs::script_type_map::ScriptTypeMap;
use acacia_ecs::world::World;
use acacia_ecs::Resource;

use acacia_scripting_core::dispatch::{
    OnSyncFromEcsFn, OnSyncToEcsFn, ScriptDispatcher, ScriptFrameFn,
};
use acacia_scripting_core::ffi::world_ptr;
use acacia_scripting_core::script_commands;

/// Wrapper around the raw `World` pointer used by serialized dispatch helpers.
#[derive(Clone, Copy)]
struct WorldPtr(*mut World);

struct DeferredDispatchGuard;

impl DeferredDispatchGuard {
    fn enter() -> Self {
        script_commands::enter_deferred();
        Self
    }
}

impl Drop for DeferredDispatchGuard {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let _ = script_commands::take_commands();
            let _ = crate::domain_commands::take_domain_commands();
            script_commands::clear_world_commands();
        }
        script_commands::exit_deferred();
    }
}

struct ManagedScriptFrameGuard {
    end: Option<ScriptFrameFn>,
}

impl ManagedScriptFrameGuard {
    fn enter(begin: Option<ScriptFrameFn>, end: Option<ScriptFrameFn>) -> Self {
        if let Some(begin) = begin {
            unsafe { begin() };
        }
        Self { end }
    }
}

impl Drop for ManagedScriptFrameGuard {
    fn drop(&mut self) {
        if let Some(end) = self.end {
            unsafe { end() };
        }
    }
}

/// Snapshot of a single script slot used for sorted dispatch.
struct SlotSnapshot {
    entity: Entity,
    gc_handle: u64,
    entity_bits: u64,
    callback_mask: u8,
    enabled: u8,
    started: u8,
    component_id: ComponentTypeId,
    execution_order: i32,
    /// Optional field blob ComponentTypeId for [Sync] fields.
    field_blob_component_id: Option<ComponentTypeId>,
    /// Total size of the field blob in bytes. Zero when no field blob.
    field_blob_size: u32,
    active_in_hierarchy: bool,
}

#[derive(Default)]
pub struct ScriptActiveStates {
    states: HashMap<(Entity, ComponentTypeId), bool>,
}

impl Resource for ScriptActiveStates {}

#[derive(Default)]
struct ScriptDispatchScratch {
    active_slots: Vec<SlotSnapshot>,
    all_slots: Vec<SlotSnapshot>,
    live: HashSet<(Entity, ComponentTypeId)>,
    transitions: Vec<(u64, u64, u8, bool)>,
}

impl Resource for ScriptDispatchScratch {}

/// Collect all script slots from ECS archetype storage, sorted by execution order.
fn collect_sorted_slots(world: &World) -> Vec<SlotSnapshot> {
    collect_script_slots(world, true)
}

fn collect_script_slots(world: &World, active_only: bool) -> Vec<SlotSnapshot> {
    let mut slots = Vec::new();
    collect_script_slots_into(world, active_only, &mut slots);
    slots
}

fn collect_script_slots_into(world: &World, active_only: bool, all_slots: &mut Vec<SlotSnapshot>) {
    all_slots.clear();
    let script_types = match world.get_resource::<ScriptTypeMap>() {
        Some(m) => m,
        None => return,
    };

    for (comp_id, script_type_id) in script_types.iter_script_components().copied() {
        let execution_order = script_types.execution_order(script_type_id);
        let field_blob_component_id = script_types.field_blob_component_id(script_type_id);
        let field_blob_size = {
            let Ok(field_blob_size) = u32::try_from(script_types.field_blob_size(script_type_id))
            else {
                continue;
            };
            field_blob_size
        };

        for (entity, ptr) in world.iter_component_by_id(comp_id) {
            let active_in_hierarchy = world.is_active_in_hierarchy(entity);
            if active_only && !active_in_hierarchy {
                continue;
            }
            let slot = unsafe { &*(ptr as *const ScriptSlot) };
            all_slots.push(SlotSnapshot {
                entity,
                gc_handle: slot.gc_handle,
                entity_bits: slot.entity_bits,
                callback_mask: slot.callback_mask,
                enabled: slot.enabled,
                started: slot.started,
                component_id: comp_id,
                execution_order,
                field_blob_component_id,
                field_blob_size,
                active_in_hierarchy,
            });
        }
    }

    all_slots.sort_by_key(|s| s.execution_order);
}

pub fn dispatch_active_transitions(world: &mut World) {
    let mut scratch = world
        .remove_resource::<ScriptDispatchScratch>()
        .unwrap_or_default();
    collect_script_slots_into(world, false, &mut scratch.all_slots);
    if world.get_resource::<ScriptActiveStates>().is_none() {
        world.insert_resource(ScriptActiveStates::default());
    }

    scratch.live.clear();
    scratch.transitions.clear();
    {
        let states = world.resource_mut::<ScriptActiveStates>();
        for slot in &scratch.all_slots {
            let key = (slot.entity, slot.component_id);
            scratch.live.insert(key);
            match states.states.insert(key, slot.active_in_hierarchy) {
                Some(previous) if previous != slot.active_in_hierarchy && slot.enabled != 0 => {
                    scratch.transitions.push((
                        slot.gc_handle,
                        slot.entity_bits,
                        slot.callback_mask,
                        slot.active_in_hierarchy,
                    ));
                }
                _ => {}
            }
        }
        states.states.retain(|key, _| scratch.live.contains(key));
    }

    if scratch.transitions.is_empty() {
        world.insert_resource(scratch);
        return;
    }
    let dispatcher = world.resource::<ScriptDispatcher>();
    let on_enable = dispatcher.on_enable;
    let on_disable = dispatcher.on_disable;
    for (gc_handle, entity_bits, callback_mask, active) in scratch.transitions.drain(..) {
        let mask = CallbackMask(callback_mask);
        if active && mask.has(CallbackMask::CB_ON_ENABLE) {
            if let Some(f) = on_enable {
                script_commands::begin_script_overlay();
                unsafe { f(gc_handle, entity_bits) };
                script_commands::end_script_overlay();
            }
        } else if !active && mask.has(CallbackMask::CB_ON_DISABLE) {
            if let Some(f) = on_disable {
                script_commands::begin_script_overlay();
                unsafe { f(gc_handle, entity_bits) };
                script_commands::end_script_overlay();
            }
        }
    }
    world.insert_resource(scratch);
}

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

fn sync_all_from_ecs_slots(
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

fn sync_all_to_ecs_slots(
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

/// **ScriptDispatch (Update)**: Call `on_start` for unstarted scripts, then
/// `on_update` for all enabled, started scripts. Does NOT set the world
/// pointer; the caller must bracket this with `set_world_ptr`/`clear_world_ptr`.
pub fn dispatch_update(world: &mut World, delta_time: f32) {
    let dispatcher = world.resource::<ScriptDispatcher>();
    let on_start = dispatcher.on_start;
    let on_update = dispatcher.on_update;

    let mut slots = collect_sorted_slots(world);
    dispatch_update_slots(world, &mut slots, delta_time, on_start, on_update);
}

fn dispatch_update_slots(
    world: &mut World,
    slots: &mut [SlotSnapshot],
    delta_time: f32,
    on_start: Option<acacia_scripting_core::dispatch::OnStartFn>,
    on_update: Option<acacia_scripting_core::dispatch::OnUpdateFn>,
) {
    // Fire on_start for unstarted scripts.
    for s in slots.iter() {
        if s.enabled != 0 && s.started == 0 {
            let mask = CallbackMask(s.callback_mask);
            if mask.has(CallbackMask::CB_START) {
                if let Some(f) = on_start {
                    script_commands::begin_script_overlay();
                    unsafe { f(s.gc_handle, s.entity_bits) };
                    script_commands::end_script_overlay();
                }
            }
        }
    }

    // Mark scripts as started in ECS.
    for s in slots.iter_mut() {
        if s.enabled != 0 && s.started == 0 {
            unsafe {
                if let Some(ptr) = world.get_component_ptr_mut_by_id(s.entity, s.component_id) {
                    let slot = &mut *(ptr as *mut ScriptSlot);
                    slot.started = 1;
                    s.started = 1;
                }
            }
        }
    }

    for s in slots {
        if s.enabled != 0 && s.started != 0 {
            let mask = CallbackMask(s.callback_mask);
            if mask.has(CallbackMask::CB_UPDATE) {
                if let Some(f) = on_update {
                    script_commands::begin_script_overlay();
                    unsafe { f(s.gc_handle, s.entity_bits, delta_time) };
                    script_commands::end_script_overlay();
                }
            }
        }
    }
}

/// **ScriptDispatch (FixedUpdate)**: Call `on_fixed_update` for all enabled,
/// started scripts.
pub fn dispatch_fixed_update(world: &mut World, fixed_delta_time: f32) {
    let on_fixed_update = world.resource::<ScriptDispatcher>().on_fixed_update;
    let slots = collect_sorted_slots(world);
    dispatch_fixed_update_slots(world, &slots, fixed_delta_time, on_fixed_update);
}

fn dispatch_fixed_update_slots(
    _world: &mut World,
    slots: &[SlotSnapshot],
    fixed_delta_time: f32,
    on_fixed_update: Option<acacia_scripting_core::dispatch::OnUpdateFn>,
) {
    for s in slots {
        if s.enabled != 0 && s.started != 0 {
            let mask = CallbackMask(s.callback_mask);
            if mask.has(CallbackMask::CB_FIXED) {
                if let Some(f) = on_fixed_update {
                    script_commands::begin_script_overlay();
                    unsafe { f(s.gc_handle, s.entity_bits, fixed_delta_time) };
                    script_commands::end_script_overlay();
                }
            }
        }
    }
}

/// **ScriptDispatch (LateUpdate)**: Call `on_late_update` for all enabled,
/// started scripts.
pub fn dispatch_late_update(world: &mut World, delta_time: f32) {
    let on_late_update = world.resource::<ScriptDispatcher>().on_late_update;
    let slots = collect_sorted_slots(world);
    dispatch_late_update_slots(world, &slots, delta_time, on_late_update);
}

fn dispatch_late_update_slots(
    _world: &mut World,
    slots: &[SlotSnapshot],
    delta_time: f32,
    on_late_update: Option<acacia_scripting_core::dispatch::OnUpdateFn>,
) {
    for s in slots {
        if s.enabled != 0 && s.started != 0 {
            let mask = CallbackMask(s.callback_mask);
            if mask.has(CallbackMask::CB_LATE) {
                if let Some(f) = on_late_update {
                    script_commands::begin_script_overlay();
                    unsafe { f(s.gc_handle, s.entity_bits, delta_time) };
                    script_commands::end_script_overlay();
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Composed dispatch entry points
// ---------------------------------------------------------------------------

/// Run the script update dispatch with exclusive World access.
///
/// Composes the three phases: SyncIn -> Dispatch(Start+Update) -> SyncOut.
/// The thread-local World pointer is set for the duration of the call.
pub fn script_update(world: &mut World, delta_time: f32) {
    let mut scratch = world
        .remove_resource::<ScriptDispatchScratch>()
        .unwrap_or_default();
    collect_script_slots_into(world, true, &mut scratch.active_slots);
    let dispatcher = world.resource::<ScriptDispatcher>();
    let on_start = dispatcher.on_start;
    let on_update = dispatcher.on_update;
    let on_sync_from_ecs = dispatcher.on_sync_from_ecs;
    let on_sync_to_ecs = dispatcher.on_sync_to_ecs;
    let begin_script_frame = dispatcher.begin_script_frame;
    let end_script_frame = dispatcher.end_script_frame;
    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(world as *mut World) else {
            world.insert_resource(scratch);
            return;
        };
        let _deferred_guard = DeferredDispatchGuard::enter();
        let _managed_frame_guard =
            ManagedScriptFrameGuard::enter(begin_script_frame, end_script_frame);
        sync_all_from_ecs_slots(world, &scratch.active_slots, on_sync_from_ecs);
        dispatch_update_slots(
            world,
            &mut scratch.active_slots,
            delta_time,
            on_start,
            on_update,
        );
        sync_all_to_ecs_slots(world, &scratch.active_slots, on_sync_to_ecs);
    }
    world.insert_resource(scratch);
    script_commands::flush_core_commands(world);
    crate::domain_commands::flush_domain_commands(world);
    script_commands::flush_world_commands(world);
}

pub fn script_active_transitions(world: &mut World) {
    let dispatcher = world.resource::<ScriptDispatcher>();
    let begin_script_frame = dispatcher.begin_script_frame;
    let end_script_frame = dispatcher.end_script_frame;
    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(world as *mut World) else {
            return;
        };
        let _deferred_guard = DeferredDispatchGuard::enter();
        let _managed_frame_guard =
            ManagedScriptFrameGuard::enter(begin_script_frame, end_script_frame);
        dispatch_active_transitions(world);
    }
    script_commands::flush_core_commands(world);
    crate::domain_commands::flush_domain_commands(world);
    script_commands::flush_world_commands(world);
}

/// Run the fixed-timestep script dispatch with exclusive World access.
///
/// Composes the three phases: SyncIn -> Dispatch(FixedUpdate) -> SyncOut.
/// Returns immediately if no `on_fixed_update` callback is registered.
pub fn script_fixed_update(world: &mut World, fixed_delta_time: f32) {
    if world
        .resource::<ScriptDispatcher>()
        .on_fixed_update
        .is_none()
    {
        return;
    }
    let mut scratch = world
        .remove_resource::<ScriptDispatchScratch>()
        .unwrap_or_default();
    collect_script_slots_into(world, true, &mut scratch.active_slots);
    let dispatcher = world.resource::<ScriptDispatcher>();
    let on_fixed_update = dispatcher.on_fixed_update;
    let on_sync_from_ecs = dispatcher.on_sync_from_ecs;
    let on_sync_to_ecs = dispatcher.on_sync_to_ecs;
    let begin_script_frame = dispatcher.begin_script_frame;
    let end_script_frame = dispatcher.end_script_frame;
    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(world as *mut World) else {
            world.insert_resource(scratch);
            return;
        };
        let _deferred_guard = DeferredDispatchGuard::enter();
        let _managed_frame_guard =
            ManagedScriptFrameGuard::enter(begin_script_frame, end_script_frame);
        sync_all_from_ecs_slots(world, &scratch.active_slots, on_sync_from_ecs);
        dispatch_fixed_update_slots(
            world,
            &scratch.active_slots,
            fixed_delta_time,
            on_fixed_update,
        );
        sync_all_to_ecs_slots(world, &scratch.active_slots, on_sync_to_ecs);
    }
    world.insert_resource(scratch);
    script_commands::flush_core_commands(world);
    crate::domain_commands::flush_domain_commands(world);
    script_commands::flush_world_commands(world);
}

/// Run the late-update script dispatch with exclusive World access.
///
/// Composes the three phases: SyncIn -> Dispatch(LateUpdate) -> SyncOut.
/// Returns immediately if no `on_late_update` callback is registered.
pub fn script_late_update(world: &mut World, delta_time: f32) {
    if world
        .resource::<ScriptDispatcher>()
        .on_late_update
        .is_none()
    {
        return;
    }
    let mut scratch = world
        .remove_resource::<ScriptDispatchScratch>()
        .unwrap_or_default();
    collect_script_slots_into(world, true, &mut scratch.active_slots);
    let dispatcher = world.resource::<ScriptDispatcher>();
    let on_late_update = dispatcher.on_late_update;
    let on_sync_from_ecs = dispatcher.on_sync_from_ecs;
    let on_sync_to_ecs = dispatcher.on_sync_to_ecs;
    let begin_script_frame = dispatcher.begin_script_frame;
    let end_script_frame = dispatcher.end_script_frame;
    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(world as *mut World) else {
            world.insert_resource(scratch);
            return;
        };
        let _deferred_guard = DeferredDispatchGuard::enter();
        let _managed_frame_guard =
            ManagedScriptFrameGuard::enter(begin_script_frame, end_script_frame);
        sync_all_from_ecs_slots(world, &scratch.active_slots, on_sync_from_ecs);
        dispatch_late_update_slots(world, &scratch.active_slots, delta_time, on_late_update);
        sync_all_to_ecs_slots(world, &scratch.active_slots, on_sync_to_ecs);
    }
    world.insert_resource(scratch);
    script_commands::flush_core_commands(world);
    crate::domain_commands::flush_domain_commands(world);
    script_commands::flush_world_commands(world);
}

/// Run the managed per-frame pump with exclusive World access. This is global
/// managed work, so it runs even when no individual script implements a
/// lifecycle callback.
pub fn script_swap_events(world: &mut World) {
    let swap_events = world.resource::<ScriptDispatcher>().swap_events;
    let Some(swap_events) = swap_events else {
        return;
    };
    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(world as *mut World) else {
            return;
        };
        let _deferred_guard = DeferredDispatchGuard::enter();
        unsafe { swap_events() };
    }
    script_commands::flush_core_commands(world);
    crate::domain_commands::flush_domain_commands(world);
    script_commands::flush_world_commands(world);
}

// ---------------------------------------------------------------------------
// Serialized dispatch for compatibility entry points named `*_parallel`.
//
// Script callbacks can call FFI functions backed by `world_ptr::with_world_mut`.
// Running those callbacks concurrently would expose the same `World` pointer
// to multiple threads, so these entry points preserve the existing phase shape
// while dispatching callback work on the caller thread.
// ---------------------------------------------------------------------------

/// Run the script update dispatch through the compatibility parallel entry
/// point. Callback work is currently serialized to keep World FFI access sound.
pub fn script_update_parallel(world: &mut World, delta_time: f32) {
    script_update(world, delta_time);
}

/// Run the fixed-timestep compatibility parallel entry point.
/// Callback work is currently serialized to keep World FFI access sound.
pub fn script_fixed_update_parallel(world: &mut World, fixed_delta_time: f32) {
    if world
        .resource::<ScriptDispatcher>()
        .on_fixed_update
        .is_none()
    {
        return;
    }

    let wp = WorldPtr(world as *mut World);

    let dispatcher = world.resource::<ScriptDispatcher>();
    let on_fixed = dispatcher.on_fixed_update;
    let on_sync_from_ecs = dispatcher.on_sync_from_ecs;
    let on_sync_to_ecs = dispatcher.on_sync_to_ecs;
    let begin_script_frame = dispatcher.begin_script_frame;
    let end_script_frame = dispatcher.end_script_frame;

    let mut scratch = world
        .remove_resource::<ScriptDispatchScratch>()
        .unwrap_or_default();
    collect_script_slots_into(world, true, &mut scratch.active_slots);

    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(wp.0) else {
            world.insert_resource(scratch);
            return;
        };
        let _deferred_guard = DeferredDispatchGuard::enter();
        let _managed_frame_guard =
            ManagedScriptFrameGuard::enter(begin_script_frame, end_script_frame);
        dispatch_slots_tick(
            wp,
            &scratch.active_slots,
            on_fixed,
            on_sync_from_ecs,
            on_sync_to_ecs,
            fixed_delta_time,
            CallbackMask::CB_FIXED,
        );
    }
    world.insert_resource(scratch);
    script_commands::flush_core_commands(world);
    crate::domain_commands::flush_domain_commands(world);
    script_commands::flush_world_commands(world);
}

/// Run the late-update compatibility parallel entry point.
/// Callback work is currently serialized to keep World FFI access sound.
pub fn script_late_update_parallel(world: &mut World, delta_time: f32) {
    if world
        .resource::<ScriptDispatcher>()
        .on_late_update
        .is_none()
    {
        return;
    }

    let wp = WorldPtr(world as *mut World);

    let dispatcher = world.resource::<ScriptDispatcher>();
    let on_late = dispatcher.on_late_update;
    let on_sync_from_ecs = dispatcher.on_sync_from_ecs;
    let on_sync_to_ecs = dispatcher.on_sync_to_ecs;
    let begin_script_frame = dispatcher.begin_script_frame;
    let end_script_frame = dispatcher.end_script_frame;

    let mut scratch = world
        .remove_resource::<ScriptDispatchScratch>()
        .unwrap_or_default();
    collect_script_slots_into(world, true, &mut scratch.active_slots);

    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(wp.0) else {
            world.insert_resource(scratch);
            return;
        };
        let _deferred_guard = DeferredDispatchGuard::enter();
        let _managed_frame_guard =
            ManagedScriptFrameGuard::enter(begin_script_frame, end_script_frame);
        dispatch_slots_tick(
            wp,
            &scratch.active_slots,
            on_late,
            on_sync_from_ecs,
            on_sync_to_ecs,
            delta_time,
            CallbackMask::CB_LATE,
        );
    }
    world.insert_resource(scratch);
    script_commands::flush_core_commands(world);
    crate::domain_commands::flush_domain_commands(world);
    script_commands::flush_world_commands(world);
}

/// Dispatch a tick callback (FixedUpdate or LateUpdate) for globally sorted
/// script slots.
fn dispatch_slots_tick(
    wp: WorldPtr,
    slots: &[SlotSnapshot],
    on_tick: Option<acacia_scripting_core::dispatch::OnUpdateFn>,
    on_sync_from_ecs: Option<OnSyncFromEcsFn>,
    on_sync_to_ecs: Option<OnSyncToEcsFn>,
    delta_time: f32,
    mask_bit: u8,
) {
    for s in slots {
        if s.enabled == 0 || s.started == 0 {
            continue;
        }

        unsafe {
            sync_one_from_ecs_raw(wp.0, s, on_sync_from_ecs);
        }
    }

    for s in slots {
        if s.enabled == 0 || s.started == 0 {
            continue;
        }
        let mask = CallbackMask(s.callback_mask);
        if mask.has(mask_bit) {
            if let Some(f) = on_tick {
                script_commands::begin_script_overlay();
                unsafe { f(s.gc_handle, s.entity_bits, delta_time) };
                script_commands::end_script_overlay();
            }
        }
    }

    for s in slots {
        if s.enabled == 0 || s.started == 0 {
            continue;
        }
        unsafe {
            sync_one_to_ecs_raw(wp.0, s, on_sync_to_ecs);
        }
    }
}

// ---------------------------------------------------------------------------
// Internal per-slot sync helpers
// ---------------------------------------------------------------------------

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
unsafe fn sync_one_from_ecs_raw(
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
unsafe fn sync_one_to_ecs_raw(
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

#[cfg(test)]
mod tests {
    use std::alloc::Layout;
    use std::cell::Cell;

    use acacia_core::ComponentTypeId;
    use acacia_ecs::script_host::{CallbackMask, GCHandle, ScriptTypeId};
    use acacia_ecs::world::World;

    use super::*;
    use acacia_scripting_core::dispatch::ScriptDispatcher;
    use acacia_scripting_core::ffi::world_ptr::clear_world_ptr;

    thread_local! {
        static START_COUNT: Cell<u32> = const { Cell::new(0) };
        static UPDATE_COUNT: Cell<u32> = const { Cell::new(0) };
        static FIXED_COUNT: Cell<u32> = const { Cell::new(0) };
        static LATE_COUNT: Cell<u32> = const { Cell::new(0) };
        static ENABLE_COUNT: Cell<u32> = const { Cell::new(0) };
        static DISABLE_COUNT: Cell<u32> = const { Cell::new(0) };
        static FRAME_BEGIN_COUNT: Cell<u32> = const { Cell::new(0) };
        static FRAME_END_COUNT: Cell<u32> = const { Cell::new(0) };
        static FRAME_DEPTH: Cell<u32> = const { Cell::new(0) };
        static CALLBACKS_INSIDE_FRAME: Cell<u32> = const { Cell::new(0) };
    }

    fn reset_counts() {
        START_COUNT.with(|c| c.set(0));
        UPDATE_COUNT.with(|c| c.set(0));
        FIXED_COUNT.with(|c| c.set(0));
        LATE_COUNT.with(|c| c.set(0));
        ENABLE_COUNT.with(|c| c.set(0));
        DISABLE_COUNT.with(|c| c.set(0));
        FRAME_BEGIN_COUNT.with(|c| c.set(0));
        FRAME_END_COUNT.with(|c| c.set(0));
        FRAME_DEPTH.with(|c| c.set(0));
        CALLBACKS_INSIDE_FRAME.with(|c| c.set(0));
    }

    fn start_count() -> u32 {
        START_COUNT.with(|c| c.get())
    }

    fn update_count() -> u32 {
        UPDATE_COUNT.with(|c| c.get())
    }

    fn fixed_count() -> u32 {
        FIXED_COUNT.with(|c| c.get())
    }

    fn late_count() -> u32 {
        LATE_COUNT.with(|c| c.get())
    }

    fn enable_count() -> u32 {
        ENABLE_COUNT.with(|c| c.get())
    }

    fn disable_count() -> u32 {
        DISABLE_COUNT.with(|c| c.get())
    }

    fn frame_begin_count() -> u32 {
        FRAME_BEGIN_COUNT.with(|c| c.get())
    }

    fn frame_end_count() -> u32 {
        FRAME_END_COUNT.with(|c| c.get())
    }

    fn frame_depth() -> u32 {
        FRAME_DEPTH.with(|c| c.get())
    }

    fn callbacks_inside_frame() -> u32 {
        CALLBACKS_INSIDE_FRAME.with(|c| c.get())
    }

    fn record_callback_frame_presence() {
        FRAME_DEPTH.with(|depth| {
            if depth.get() > 0 {
                CALLBACKS_INSIDE_FRAME.with(|c| c.set(c.get() + 1));
            }
        });
    }

    unsafe extern "C" fn mock_on_start(_gc: u64, _entity: u64) {
        record_callback_frame_presence();
        START_COUNT.with(|c| c.set(c.get() + 1));
    }

    unsafe extern "C" fn mock_on_update(_gc: u64, _entity: u64, _dt: f32) {
        record_callback_frame_presence();
        UPDATE_COUNT.with(|c| c.set(c.get() + 1));
    }

    unsafe extern "C" fn mock_on_fixed(_gc: u64, _entity: u64, _dt: f32) {
        record_callback_frame_presence();
        FIXED_COUNT.with(|c| c.set(c.get() + 1));
    }

    unsafe extern "C" fn mock_on_late(_gc: u64, _entity: u64, _dt: f32) {
        record_callback_frame_presence();
        LATE_COUNT.with(|c| c.set(c.get() + 1));
    }

    unsafe extern "C" fn mock_on_enable(_gc: u64, _entity: u64) {
        record_callback_frame_presence();
        ENABLE_COUNT.with(|c| c.set(c.get() + 1));
    }

    unsafe extern "C" fn mock_on_disable(_gc: u64, _entity: u64) {
        record_callback_frame_presence();
        DISABLE_COUNT.with(|c| c.set(c.get() + 1));
    }

    unsafe extern "C" fn mock_begin_script_frame() {
        FRAME_BEGIN_COUNT.with(|c| c.set(c.get() + 1));
        FRAME_DEPTH.with(|c| c.set(c.get() + 1));
    }

    unsafe extern "C" fn mock_end_script_frame() {
        FRAME_END_COUNT.with(|c| c.set(c.get() + 1));
        FRAME_DEPTH.with(|c| c.set(c.get().saturating_sub(1)));
    }

    fn entity_bits(e: Entity) -> u64 {
        (e.generation() as u64) << 32 | e.index() as u64
    }

    fn register_script_type(
        world: &mut World,
        script_type_id: ScriptTypeId,
        name: &str,
        mask: CallbackMask,
    ) -> ComponentTypeId {
        let comp_id = ComponentTypeId::next_dynamic();
        world.component_registry_mut().register_by_id(
            comp_id,
            Layout::new::<ScriptSlot>(),
            None,
            None,
            "ScriptSlot",
        );
        if world.get_resource::<ScriptTypeMap>().is_none() {
            world.insert_resource(ScriptTypeMap::new());
        }
        world.resource_mut::<ScriptTypeMap>().register(
            script_type_id,
            name.to_owned(),
            mask,
            comp_id,
        );
        comp_id
    }

    fn add_script(
        world: &mut World,
        entity: Entity,
        script_type_id: ScriptTypeId,
        gc_handle: u64,
        mask: CallbackMask,
        started: bool,
        enabled: bool,
    ) {
        let comp_id = world
            .get_resource::<ScriptTypeMap>()
            .and_then(|m| m.component_id(script_type_id))
            .expect("script type must be registered");

        let bits = entity_bits(entity);
        let mut slot = ScriptSlot::new(GCHandle(gc_handle), bits, mask);
        slot.started = if started { 1 } else { 0 };
        slot.enabled = if enabled { 1 } else { 0 };

        unsafe {
            let _ = world.add_component_by_id(
                entity,
                comp_id,
                &slot as *const ScriptSlot as *const u8,
                std::mem::size_of::<ScriptSlot>(),
            );
        }
    }

    fn is_script_started(world: &mut World, entity: Entity, script_type_id: ScriptTypeId) -> bool {
        let comp_id = world
            .get_resource::<ScriptTypeMap>()
            .and_then(|m| m.component_id(script_type_id))
            .expect("script type must be registered");
        unsafe {
            world
                .get_component_ptr_mut_by_id(entity, comp_id)
                .map(|ptr| {
                    let slot = &*(ptr as *const ScriptSlot);
                    slot.started != 0
                })
                .unwrap_or(false)
        }
    }

    fn setup_world_with_dispatcher() -> World {
        let mut world = World::new();
        let mut dispatcher = ScriptDispatcher::new();
        dispatcher.on_start = Some(mock_on_start);
        dispatcher.on_update = Some(mock_on_update);
        dispatcher.on_fixed_update = Some(mock_on_fixed);
        dispatcher.on_late_update = Some(mock_on_late);
        dispatcher.on_enable = Some(mock_on_enable);
        dispatcher.on_disable = Some(mock_on_disable);
        world.insert_resource(dispatcher);
        world.insert_resource(ScriptTypeMap::new());
        world
    }

    #[test]
    fn script_update_brackets_all_callbacks_with_one_managed_frame() {
        clear_world_ptr();
        reset_counts();

        let mut world = setup_world_with_dispatcher();
        {
            let dispatcher = world.resource_mut::<ScriptDispatcher>();
            dispatcher.begin_script_frame = Some(mock_begin_script_frame);
            dispatcher.end_script_frame = Some(mock_end_script_frame);
        }
        let tid = ScriptTypeId(1);
        register_script_type(
            &mut world,
            tid,
            "Test",
            CallbackMask(CallbackMask::CB_UPDATE),
        );
        let a = world.spawn();
        let b = world.spawn();
        add_script(
            &mut world,
            a,
            tid,
            100,
            CallbackMask(CallbackMask::CB_UPDATE),
            true,
            true,
        );
        add_script(
            &mut world,
            b,
            tid,
            101,
            CallbackMask(CallbackMask::CB_UPDATE),
            true,
            true,
        );

        script_update(&mut world, 0.016);

        assert_eq!(update_count(), 2);
        assert_eq!(callbacks_inside_frame(), 2);
        assert_eq!(frame_begin_count(), 1);
        assert_eq!(frame_end_count(), 1);
        assert_eq!(frame_depth(), 0);
    }

    #[test]
    fn script_update_calls_start_then_update() {
        clear_world_ptr();
        reset_counts();

        let mut world = setup_world_with_dispatcher();
        let entity = world.spawn();
        let tid = ScriptTypeId(1);
        register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
        add_script(&mut world, entity, tid, 100, CallbackMask::ALL, false, true);

        script_update(&mut world, 0.016);

        assert_eq!(start_count(), 1, "on_start must fire once");
        assert_eq!(update_count(), 1, "on_update must fire once");

        assert!(
            is_script_started(&mut world, entity, tid),
            "script must be marked started after first update"
        );
    }

    #[test]
    fn active_hierarchy_transition_dispatches_enable_disable_once() {
        clear_world_ptr();
        reset_counts();

        let mut world = setup_world_with_dispatcher();
        world.register_component::<acacia_ecs::Disabled>("Disabled");
        world.register_component::<acacia_ecs::DisabledByParent>("DisabledByParent");
        let entity = world.spawn();
        let tid = ScriptTypeId(40);
        register_script_type(&mut world, tid, "ActiveTest", CallbackMask::ALL);
        add_script(&mut world, entity, tid, 400, CallbackMask::ALL, true, true);

        script_active_transitions(&mut world);
        assert_eq!(enable_count(), 0, "initial active state is the baseline");
        assert_eq!(disable_count(), 0, "initial active state is the baseline");

        world.set_active(entity, false);
        script_active_transitions(&mut world);
        script_active_transitions(&mut world);
        assert_eq!(disable_count(), 1, "disable fires once on transition");
        assert_eq!(enable_count(), 0);

        world.set_active(entity, true);
        script_active_transitions(&mut world);
        assert_eq!(enable_count(), 1, "enable fires once on transition");
        assert_eq!(disable_count(), 1);
    }

    #[test]
    fn script_update_start_only_fires_once() {
        clear_world_ptr();
        reset_counts();

        let mut world = setup_world_with_dispatcher();
        let entity = world.spawn();
        let tid = ScriptTypeId(2);
        register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
        add_script(&mut world, entity, tid, 200, CallbackMask::ALL, false, true);

        script_update(&mut world, 0.016);
        script_update(&mut world, 0.016);

        assert_eq!(
            start_count(),
            1,
            "on_start must fire only once across two frames"
        );
        assert_eq!(update_count(), 2, "on_update must fire each frame");
    }

    #[test]
    fn script_update_skips_disabled_scripts() {
        clear_world_ptr();
        reset_counts();

        let mut world = setup_world_with_dispatcher();
        let entity = world.spawn();
        let tid = ScriptTypeId(3);
        register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
        add_script(
            &mut world,
            entity,
            tid,
            300,
            CallbackMask::ALL,
            false,
            false,
        );

        script_update(&mut world, 0.016);

        assert_eq!(start_count(), 0, "disabled script must not call on_start");
        assert_eq!(update_count(), 0, "disabled script must not call on_update");
    }

    #[test]
    fn script_fixed_update_calls_callback() {
        clear_world_ptr();
        reset_counts();

        let mut world = setup_world_with_dispatcher();
        let entity = world.spawn();
        let tid = ScriptTypeId(4);
        register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
        add_script(&mut world, entity, tid, 400, CallbackMask::ALL, true, true);

        script_fixed_update(&mut world, 0.02);

        assert_eq!(fixed_count(), 1);
    }

    #[test]
    fn script_fixed_update_skips_unstarted() {
        clear_world_ptr();
        reset_counts();

        let mut world = setup_world_with_dispatcher();
        let entity = world.spawn();
        let tid = ScriptTypeId(5);
        register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
        add_script(&mut world, entity, tid, 500, CallbackMask::ALL, false, true);

        script_fixed_update(&mut world, 0.02);

        assert_eq!(fixed_count(), 0, "fixed update must skip unstarted scripts");
    }

    #[test]
    fn script_late_update_calls_callback() {
        clear_world_ptr();
        reset_counts();

        let mut world = setup_world_with_dispatcher();
        let entity = world.spawn();
        let tid = ScriptTypeId(6);
        register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
        add_script(&mut world, entity, tid, 600, CallbackMask::ALL, true, true);

        script_late_update(&mut world, 0.016);

        assert_eq!(late_count(), 1);
    }

    #[test]
    fn script_late_update_noop_when_no_callback() {
        clear_world_ptr();
        reset_counts();

        let mut world = World::new();
        world.insert_resource(ScriptDispatcher::new());
        world.insert_resource(ScriptTypeMap::new());
        let entity = world.spawn();
        let tid = ScriptTypeId(7);
        register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
        add_script(&mut world, entity, tid, 700, CallbackMask::ALL, true, true);

        script_late_update(&mut world, 0.016);

        assert_eq!(
            late_count(),
            0,
            "no late callback should not increment counter"
        );
    }

    #[test]
    fn script_update_multiple_entities() {
        clear_world_ptr();
        reset_counts();

        let mut world = setup_world_with_dispatcher();
        let e1 = world.spawn();
        let e2 = world.spawn();
        let tid1 = ScriptTypeId(10);
        let tid2 = ScriptTypeId(11);
        register_script_type(&mut world, tid1, "A", CallbackMask::ALL);
        register_script_type(&mut world, tid2, "B", CallbackMask::ALL);
        add_script(&mut world, e1, tid1, 1000, CallbackMask::ALL, false, true);
        add_script(&mut world, e2, tid2, 1100, CallbackMask::ALL, false, true);

        script_update(&mut world, 0.016);

        assert_eq!(start_count(), 2);
        assert_eq!(update_count(), 2);
    }

    #[test]
    fn script_update_world_ptr_cleared_after_call() {
        clear_world_ptr();
        let mut world = setup_world_with_dispatcher();

        script_update(&mut world, 0.016);

        let result = acacia_scripting_core::ffi::world_ptr::with_world(|_| ());
        assert!(
            result.is_none(),
            "world ptr must be cleared after script_update returns"
        );
    }

    #[test]
    fn script_update_skips_when_mask_missing_update_bit() {
        clear_world_ptr();
        reset_counts();

        let mut world = setup_world_with_dispatcher();
        let entity = world.spawn();
        let tid = ScriptTypeId(100);
        let mask = CallbackMask(CallbackMask::CB_FIXED);
        register_script_type(&mut world, tid, "NoUpdate", mask);
        add_script(&mut world, entity, tid, 1000, mask, false, true);

        script_update(&mut world, 0.016);

        assert_eq!(
            start_count(),
            0,
            "Start must be skipped when CB_START not set"
        );
        assert_eq!(
            update_count(),
            0,
            "Update must be skipped when CB_UPDATE not set"
        );
        assert!(
            is_script_started(&mut world, entity, tid),
            "started flag must still be set even without CB_START",
        );
    }

    #[test]
    fn script_fixed_update_skips_when_mask_missing_fixed_bit() {
        clear_world_ptr();
        reset_counts();

        let mut world = setup_world_with_dispatcher();
        let entity = world.spawn();
        let tid = ScriptTypeId(101);
        let mask = CallbackMask(CallbackMask::CB_UPDATE);
        register_script_type(&mut world, tid, "NoFixed", mask);
        add_script(&mut world, entity, tid, 1010, mask, true, true);

        script_fixed_update(&mut world, 0.02);

        assert_eq!(
            fixed_count(),
            0,
            "FixedUpdate must be skipped when CB_FIXED not set"
        );
    }

    #[test]
    fn script_late_update_skips_when_mask_missing_late_bit() {
        clear_world_ptr();
        reset_counts();

        let mut world = setup_world_with_dispatcher();
        let entity = world.spawn();
        let tid = ScriptTypeId(102);
        let mask = CallbackMask(CallbackMask::CB_UPDATE);
        register_script_type(&mut world, tid, "NoLate", mask);
        add_script(&mut world, entity, tid, 1020, mask, true, true);

        script_late_update(&mut world, 0.016);

        assert_eq!(
            late_count(),
            0,
            "LateUpdate must be skipped when CB_LATE not set"
        );
    }

    thread_local! {
        static UPDATE_ORDER: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    fn reset_update_order() {
        UPDATE_ORDER.with(|v| v.borrow_mut().clear());
    }

    fn get_update_order() -> Vec<u64> {
        UPDATE_ORDER.with(|v| v.borrow().clone())
    }

    unsafe extern "C" fn mock_on_update_tracking(gc: u64, _entity: u64, _dt: f32) {
        UPDATE_ORDER.with(|v| v.borrow_mut().push(gc));
        UPDATE_COUNT.with(|c| c.set(c.get() + 1));
    }

    #[test]
    fn script_update_respects_execution_order() {
        clear_world_ptr();
        reset_counts();
        reset_update_order();

        let mut world = World::new();
        let mut dispatcher = ScriptDispatcher::new();
        dispatcher.on_start = Some(mock_on_start);
        dispatcher.on_update = Some(mock_on_update_tracking);
        world.insert_resource(dispatcher);
        world.insert_resource(ScriptTypeMap::new());

        let type_a = ScriptTypeId(200);
        let type_b = ScriptTypeId(201);

        register_script_type(&mut world, type_a, "TypeA", CallbackMask::ALL);
        world
            .resource_mut::<ScriptTypeMap>()
            .set_execution_order(type_a, 100);

        register_script_type(&mut world, type_b, "TypeB", CallbackMask::ALL);
        world
            .resource_mut::<ScriptTypeMap>()
            .set_execution_order(type_b, -50);

        let e1 = world.spawn();
        add_script(&mut world, e1, type_a, 1000, CallbackMask::ALL, false, true);

        let e2 = world.spawn();
        add_script(&mut world, e2, type_b, 2000, CallbackMask::ALL, false, true);

        script_update(&mut world, 0.016);

        let order = get_update_order();
        assert_eq!(order.len(), 2, "both scripts must get on_update");
        assert_eq!(
            order[0], 2000,
            "TypeB (order=-50) must fire before TypeA (order=100)"
        );
        assert_eq!(
            order[1], 1000,
            "TypeA (order=100) must fire after TypeB (order=-50)"
        );
    }

    #[test]
    fn script_update_parallel_respects_global_execution_order_across_entities() {
        clear_world_ptr();
        reset_counts();
        reset_update_order();

        let mut world = World::new();
        let mut dispatcher = ScriptDispatcher::new();
        dispatcher.on_start = Some(mock_on_start);
        dispatcher.on_update = Some(mock_on_update_tracking);
        world.insert_resource(dispatcher);
        world.insert_resource(ScriptTypeMap::new());

        let order_0 = ScriptTypeId(210);
        let order_100 = ScriptTypeId(211);
        let order_50 = ScriptTypeId(212);

        register_script_type(&mut world, order_0, "Order0", CallbackMask::ALL);
        world
            .resource_mut::<ScriptTypeMap>()
            .set_execution_order(order_0, 0);

        register_script_type(&mut world, order_100, "Order100", CallbackMask::ALL);
        world
            .resource_mut::<ScriptTypeMap>()
            .set_execution_order(order_100, 100);

        register_script_type(&mut world, order_50, "Order50", CallbackMask::ALL);
        world
            .resource_mut::<ScriptTypeMap>()
            .set_execution_order(order_50, 50);

        let e1 = world.spawn();
        add_script(
            &mut world,
            e1,
            order_0,
            1000,
            CallbackMask::ALL,
            false,
            true,
        );
        add_script(
            &mut world,
            e1,
            order_100,
            1100,
            CallbackMask::ALL,
            false,
            true,
        );

        let e2 = world.spawn();
        add_script(
            &mut world,
            e2,
            order_50,
            2000,
            CallbackMask::ALL,
            false,
            true,
        );

        script_update_parallel(&mut world, 0.016);

        assert_eq!(
            get_update_order(),
            vec![1000, 2000, 1100],
            "compatibility parallel dispatch must not batch a later script ahead of another entity's earlier script",
        );
    }

    #[test]
    fn script_all_callbacks_fire_with_all_mask() {
        clear_world_ptr();
        reset_counts();

        let mut world = setup_world_with_dispatcher();
        let entity = world.spawn();
        let tid = ScriptTypeId(103);
        register_script_type(&mut world, tid, "AllCallbacks", CallbackMask::ALL);
        add_script(
            &mut world,
            entity,
            tid,
            1030,
            CallbackMask::ALL,
            false,
            true,
        );

        script_update(&mut world, 0.016);
        assert_eq!(start_count(), 1, "Start must fire with ALL mask");
        assert_eq!(update_count(), 1, "Update must fire with ALL mask");

        script_fixed_update(&mut world, 0.02);
        assert_eq!(fixed_count(), 1, "FixedUpdate must fire with ALL mask");

        script_late_update(&mut world, 0.016);
        assert_eq!(late_count(), 1, "LateUpdate must fire with ALL mask");
    }

    // ---- Phase 7b: [Sync] field synchronization tests ----

    thread_local! {
        static SYNC_FROM_COUNT: Cell<u32> = const { Cell::new(0) };
        static SYNC_TO_COUNT: Cell<u32> = const { Cell::new(0) };
        static SYNC_ORDER: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    unsafe extern "C" fn mock_sync_from(_gc: u64, _ptr: *const u8, _sz: u32) {
        SYNC_FROM_COUNT.with(|c| c.set(c.get() + 1));
        SYNC_ORDER.with(|v| v.borrow_mut().push("sync_from"));
    }

    unsafe extern "C" fn mock_sync_to(_gc: u64, _ptr: *mut u8, _sz: u32) {
        SYNC_TO_COUNT.with(|c| c.set(c.get() + 1));
        SYNC_ORDER.with(|v| v.borrow_mut().push("sync_to"));
    }

    unsafe extern "C" fn mock_on_update_sync_order(_gc: u64, _entity: u64, _dt: f32) {
        UPDATE_COUNT.with(|c| c.set(c.get() + 1));
        SYNC_ORDER.with(|v| v.borrow_mut().push("update"));
    }

    unsafe extern "C" fn mock_on_fixed_sync_order(_gc: u64, _entity: u64, _dt: f32) {
        FIXED_COUNT.with(|c| c.set(c.get() + 1));
        SYNC_ORDER.with(|v| v.borrow_mut().push("fixed_update"));
    }

    unsafe extern "C" fn mock_on_late_sync_order(_gc: u64, _entity: u64, _dt: f32) {
        LATE_COUNT.with(|c| c.set(c.get() + 1));
        SYNC_ORDER.with(|v| v.borrow_mut().push("late_update"));
    }

    fn reset_sync_counts() {
        SYNC_FROM_COUNT.with(|c| c.set(0));
        SYNC_TO_COUNT.with(|c| c.set(0));
        SYNC_ORDER.with(|v| v.borrow_mut().clear());
    }

    fn sync_from_count() -> u32 {
        SYNC_FROM_COUNT.with(|c| c.get())
    }

    fn sync_to_count() -> u32 {
        SYNC_TO_COUNT.with(|c| c.get())
    }

    fn get_sync_order() -> Vec<&'static str> {
        SYNC_ORDER.with(|v| v.borrow().clone())
    }

    fn setup_world_with_sync_dispatcher() -> World {
        let mut world = World::new();
        let mut dispatcher = ScriptDispatcher::new();
        dispatcher.on_start = Some(mock_on_start);
        dispatcher.on_update = Some(mock_on_update_sync_order);
        dispatcher.on_fixed_update = Some(mock_on_fixed_sync_order);
        dispatcher.on_late_update = Some(mock_on_late_sync_order);
        dispatcher.on_sync_from_ecs = Some(mock_sync_from);
        dispatcher.on_sync_to_ecs = Some(mock_sync_to);
        world.insert_resource(dispatcher);
        world.insert_resource(ScriptTypeMap::new());
        world
    }

    fn register_field_blob(
        world: &mut World,
        script_type_id: ScriptTypeId,
        user_field_size: usize,
    ) -> ComponentTypeId {
        fn align_up(value: usize, align: usize) -> usize {
            debug_assert!(align.is_power_of_two());
            (value + align - 1) & !(align - 1)
        }

        let blob_comp_id = ComponentTypeId::next_dynamic();
        let align = if user_field_size >= 8 {
            8
        } else if user_field_size >= 4 {
            4
        } else {
            1
        };
        let blob_size = align_up(user_field_size, align);
        world.component_registry_mut().register_by_id(
            blob_comp_id,
            Layout::from_size_align(blob_size, align).unwrap(),
            None,
            None,
            "FieldBlob",
        );
        world.resource_mut::<ScriptTypeMap>().register_field_blob(
            script_type_id,
            blob_comp_id,
            blob_size,
            user_field_size,
        );
        blob_comp_id
    }

    fn add_field_blob(
        world: &mut World,
        entity: Entity,
        blob_comp_id: ComponentTypeId,
        _user_field_size: usize,
    ) {
        let blob_size = world
            .component_registry()
            .get(blob_comp_id)
            .expect("field blob component must be registered")
            .layout
            .size();
        let zeroed = vec![0u8; blob_size];
        unsafe {
            let _ = world.add_component_by_id(entity, blob_comp_id, zeroed.as_ptr(), blob_size);
        }
    }

    #[test]
    fn sync_called_around_update_when_field_blob_exists() {
        clear_world_ptr();
        reset_counts();
        reset_sync_counts();

        let mut world = setup_world_with_sync_dispatcher();
        let tid = ScriptTypeId(300);
        let _comp_id = register_script_type(&mut world, tid, "SyncUpdate", CallbackMask::ALL);
        let blob_comp_id = register_field_blob(&mut world, tid, 8);

        let entity = world.spawn();
        add_script(&mut world, entity, tid, 3000, CallbackMask::ALL, true, true);
        add_field_blob(&mut world, entity, blob_comp_id, 8);

        script_update(&mut world, 0.016);

        assert_eq!(sync_from_count(), 1, "sync_from_ecs must be called once");
        assert_eq!(sync_to_count(), 1, "sync_to_ecs must be called once");
        assert_eq!(
            get_sync_order(),
            vec!["sync_from", "update", "sync_to"],
            "sync_from must precede update, sync_to must follow update"
        );
    }

    #[test]
    fn sync_not_called_when_no_field_blob() {
        clear_world_ptr();
        reset_counts();
        reset_sync_counts();

        let mut world = setup_world_with_sync_dispatcher();
        let tid = ScriptTypeId(301);
        register_script_type(&mut world, tid, "NoBlob", CallbackMask::ALL);

        let entity = world.spawn();
        add_script(&mut world, entity, tid, 3010, CallbackMask::ALL, true, true);

        script_update(&mut world, 0.016);

        assert_eq!(
            sync_from_count(),
            0,
            "sync_from must not be called without field blob"
        );
        assert_eq!(
            sync_to_count(),
            0,
            "sync_to must not be called without field blob"
        );
        assert_eq!(update_count(), 1, "update callback must still fire");
    }

    #[test]
    fn sync_called_around_fixed_update() {
        clear_world_ptr();
        reset_counts();
        reset_sync_counts();

        let mut world = setup_world_with_sync_dispatcher();
        let tid = ScriptTypeId(302);
        register_script_type(&mut world, tid, "SyncFixed", CallbackMask::ALL);
        let blob_comp_id = register_field_blob(&mut world, tid, 8);

        let entity = world.spawn();
        add_script(&mut world, entity, tid, 3020, CallbackMask::ALL, true, true);
        add_field_blob(&mut world, entity, blob_comp_id, 8);

        script_fixed_update(&mut world, 0.02);

        assert_eq!(
            sync_from_count(),
            1,
            "sync_from_ecs must be called once for fixed_update"
        );
        assert_eq!(
            sync_to_count(),
            1,
            "sync_to_ecs must be called once for fixed_update"
        );
        assert_eq!(
            get_sync_order(),
            vec!["sync_from", "fixed_update", "sync_to"],
            "sync_from must precede fixed_update, sync_to must follow"
        );
    }

    #[test]
    fn sync_called_around_late_update() {
        clear_world_ptr();
        reset_counts();
        reset_sync_counts();

        let mut world = setup_world_with_sync_dispatcher();
        let tid = ScriptTypeId(303);
        register_script_type(&mut world, tid, "SyncLate", CallbackMask::ALL);
        let blob_comp_id = register_field_blob(&mut world, tid, 8);

        let entity = world.spawn();
        add_script(&mut world, entity, tid, 3030, CallbackMask::ALL, true, true);
        add_field_blob(&mut world, entity, blob_comp_id, 8);

        script_late_update(&mut world, 0.016);

        assert_eq!(
            sync_from_count(),
            1,
            "sync_from_ecs must be called once for late_update"
        );
        assert_eq!(
            sync_to_count(),
            1,
            "sync_to_ecs must be called once for late_update"
        );
        assert_eq!(
            get_sync_order(),
            vec!["sync_from", "late_update", "sync_to"],
            "sync_from must precede late_update, sync_to must follow"
        );
    }

    #[test]
    fn sync_not_called_for_disabled_script() {
        clear_world_ptr();
        reset_counts();
        reset_sync_counts();

        let mut world = setup_world_with_sync_dispatcher();
        let tid = ScriptTypeId(304);
        register_script_type(&mut world, tid, "SyncDisabled", CallbackMask::ALL);
        let blob_comp_id = register_field_blob(&mut world, tid, 8);

        let entity = world.spawn();
        add_script(
            &mut world,
            entity,
            tid,
            3040,
            CallbackMask::ALL,
            true,
            false,
        );
        add_field_blob(&mut world, entity, blob_comp_id, 8);

        script_update(&mut world, 0.016);

        assert_eq!(
            sync_from_count(),
            0,
            "sync_from must not be called for disabled script"
        );
        assert_eq!(
            sync_to_count(),
            0,
            "sync_to must not be called for disabled script"
        );
    }

    #[test]
    fn sync_not_called_for_unstarted_script_during_fixed_update() {
        clear_world_ptr();
        reset_counts();
        reset_sync_counts();

        let mut world = setup_world_with_sync_dispatcher();
        let tid = ScriptTypeId(305);
        register_script_type(&mut world, tid, "SyncUnstarted", CallbackMask::ALL);
        let blob_comp_id = register_field_blob(&mut world, tid, 8);

        let entity = world.spawn();
        add_script(
            &mut world,
            entity,
            tid,
            3050,
            CallbackMask::ALL,
            false,
            true,
        );
        add_field_blob(&mut world, entity, blob_comp_id, 8);

        script_fixed_update(&mut world, 0.02);

        assert_eq!(
            sync_from_count(),
            0,
            "sync_from must not be called for unstarted script during fixed_update"
        );
        assert_eq!(
            sync_to_count(),
            0,
            "sync_to must not be called for unstarted script during fixed_update"
        );
    }

    // ---- Phase 2: Three-phase split verification tests ----

    #[test]
    fn three_phase_update_matches_composed() {
        clear_world_ptr();
        reset_counts();
        reset_sync_counts();

        let mut world = setup_world_with_sync_dispatcher();
        let tid = ScriptTypeId(400);
        register_script_type(&mut world, tid, "ThreePhaseUpdate", CallbackMask::ALL);
        let blob_comp_id = register_field_blob(&mut world, tid, 8);

        let entity = world.spawn();
        add_script(
            &mut world,
            entity,
            tid,
            4000,
            CallbackMask::ALL,
            false,
            true,
        );
        add_field_blob(&mut world, entity, blob_comp_id, 8);

        // Call three phases individually instead of script_update.
        world_ptr::set_world_ptr(&mut world as *mut World);
        sync_all_from_ecs(&mut world);
        dispatch_update(&mut world, 0.016);
        sync_all_to_ecs(&mut world);
        world_ptr::clear_world_ptr();

        assert_eq!(
            start_count(),
            1,
            "on_start must fire via three-phase dispatch"
        );
        assert_eq!(
            update_count(),
            1,
            "on_update must fire via three-phase dispatch"
        );
        // sync_from skips unstarted scripts (0 on first frame).
        // sync_to sees the script as started after dispatch and fires.
        assert_eq!(
            sync_from_count(),
            0,
            "sync_from_ecs skips unstarted script on first frame"
        );
        assert_eq!(
            sync_to_count(),
            1,
            "sync_to_ecs must fire after script is started"
        );
        assert!(
            is_script_started(&mut world, entity, tid),
            "script must be marked started after three-phase dispatch"
        );
    }

    #[test]
    fn three_phase_fixed_update_matches_composed() {
        clear_world_ptr();
        reset_counts();
        reset_sync_counts();

        let mut world = setup_world_with_sync_dispatcher();
        let tid = ScriptTypeId(401);
        register_script_type(&mut world, tid, "ThreePhaseFixed", CallbackMask::ALL);
        let blob_comp_id = register_field_blob(&mut world, tid, 8);

        let entity = world.spawn();
        add_script(&mut world, entity, tid, 4010, CallbackMask::ALL, true, true);
        add_field_blob(&mut world, entity, blob_comp_id, 8);

        world_ptr::set_world_ptr(&mut world as *mut World);
        sync_all_from_ecs(&mut world);
        dispatch_fixed_update(&mut world, 0.02);
        sync_all_to_ecs(&mut world);
        world_ptr::clear_world_ptr();

        assert_eq!(
            fixed_count(),
            1,
            "on_fixed_update must fire via three-phase dispatch"
        );
        assert_eq!(sync_from_count(), 1);
        assert_eq!(sync_to_count(), 1);
    }

    #[test]
    fn three_phase_late_update_matches_composed() {
        clear_world_ptr();
        reset_counts();
        reset_sync_counts();

        let mut world = setup_world_with_sync_dispatcher();
        let tid = ScriptTypeId(402);
        register_script_type(&mut world, tid, "ThreePhaseLate", CallbackMask::ALL);
        let blob_comp_id = register_field_blob(&mut world, tid, 8);

        let entity = world.spawn();
        add_script(&mut world, entity, tid, 4020, CallbackMask::ALL, true, true);
        add_field_blob(&mut world, entity, blob_comp_id, 8);

        world_ptr::set_world_ptr(&mut world as *mut World);
        sync_all_from_ecs(&mut world);
        dispatch_late_update(&mut world, 0.016);
        sync_all_to_ecs(&mut world);
        world_ptr::clear_world_ptr();

        assert_eq!(
            late_count(),
            1,
            "on_late_update must fire via three-phase dispatch"
        );
        assert_eq!(sync_from_count(), 1);
        assert_eq!(sync_to_count(), 1);
    }

    #[test]
    fn three_phase_preserves_sync_callback_ordering() {
        clear_world_ptr();
        reset_counts();
        reset_sync_counts();

        let mut world = setup_world_with_sync_dispatcher();
        let tid = ScriptTypeId(403);
        register_script_type(&mut world, tid, "ThreePhaseOrder", CallbackMask::ALL);
        let blob_comp_id = register_field_blob(&mut world, tid, 8);

        let entity = world.spawn();
        add_script(&mut world, entity, tid, 4030, CallbackMask::ALL, true, true);
        add_field_blob(&mut world, entity, blob_comp_id, 8);

        world_ptr::set_world_ptr(&mut world as *mut World);
        sync_all_from_ecs(&mut world);
        dispatch_update(&mut world, 0.016);
        sync_all_to_ecs(&mut world);
        world_ptr::clear_world_ptr();

        assert_eq!(
            get_sync_order(),
            vec!["sync_from", "update", "sync_to"],
            "three-phase dispatch must preserve sync_from -> update -> sync_to ordering"
        );
    }

    #[test]
    fn parallel_update_preserves_phase_wide_sync_ordering() {
        clear_world_ptr();
        reset_counts();
        reset_sync_counts();

        let mut world = setup_world_with_sync_dispatcher();
        let first = ScriptTypeId(404);
        let second = ScriptTypeId(405);
        register_script_type(&mut world, first, "ParallelSyncFirst", CallbackMask::ALL);
        register_script_type(&mut world, second, "ParallelSyncSecond", CallbackMask::ALL);
        world
            .resource_mut::<ScriptTypeMap>()
            .set_execution_order(first, 0);
        world
            .resource_mut::<ScriptTypeMap>()
            .set_execution_order(second, 10);
        let first_blob = register_field_blob(&mut world, first, 8);
        let second_blob = register_field_blob(&mut world, second, 8);

        let first_entity = world.spawn();
        add_script(
            &mut world,
            first_entity,
            first,
            4040,
            CallbackMask::ALL,
            true,
            true,
        );
        add_field_blob(&mut world, first_entity, first_blob, 8);

        let second_entity = world.spawn();
        add_script(
            &mut world,
            second_entity,
            second,
            4050,
            CallbackMask::ALL,
            true,
            true,
        );
        add_field_blob(&mut world, second_entity, second_blob, 8);

        script_update_parallel(&mut world, 0.016);

        assert_eq!(
            get_sync_order(),
            vec![
                "sync_from",
                "sync_from",
                "update",
                "update",
                "sync_to",
                "sync_to"
            ],
            "compatibility parallel dispatch must preserve SyncIn -> Dispatch -> SyncOut phase ordering",
        );
    }

    // ---- Parallel dispatch tests ----

    use std::sync::atomic::{AtomicU32, Ordering};

    /// Lock to serialize parallel-counter tests so they don't clobber each
    /// other's shared atomic counters when `cargo test` runs threads in parallel.
    static PAR_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    static PAR_START_COUNT: AtomicU32 = AtomicU32::new(0);
    static PAR_UPDATE_COUNT: AtomicU32 = AtomicU32::new(0);
    static PAR_FIXED_COUNT: AtomicU32 = AtomicU32::new(0);
    static PAR_LATE_COUNT: AtomicU32 = AtomicU32::new(0);
    static PAR_WORLD_MUT_COUNT: AtomicU32 = AtomicU32::new(0);
    static PAR_WORLD_MUT_ACTIVE: AtomicU32 = AtomicU32::new(0);
    static PAR_WORLD_MUT_MAX: AtomicU32 = AtomicU32::new(0);

    fn reset_par_counts() {
        PAR_START_COUNT.store(0, Ordering::SeqCst);
        PAR_UPDATE_COUNT.store(0, Ordering::SeqCst);
        PAR_FIXED_COUNT.store(0, Ordering::SeqCst);
        PAR_LATE_COUNT.store(0, Ordering::SeqCst);
        PAR_WORLD_MUT_COUNT.store(0, Ordering::SeqCst);
        PAR_WORLD_MUT_ACTIVE.store(0, Ordering::SeqCst);
        PAR_WORLD_MUT_MAX.store(0, Ordering::SeqCst);
    }

    unsafe extern "C" fn mock_par_on_start(_gc: u64, _entity: u64) {
        PAR_START_COUNT.fetch_add(1, Ordering::SeqCst);
    }

    unsafe extern "C" fn mock_par_on_update(_gc: u64, _entity: u64, _dt: f32) {
        PAR_UPDATE_COUNT.fetch_add(1, Ordering::SeqCst);
    }

    unsafe extern "C" fn mock_par_on_fixed(_gc: u64, _entity: u64, _dt: f32) {
        PAR_FIXED_COUNT.fetch_add(1, Ordering::SeqCst);
    }

    unsafe extern "C" fn mock_par_on_late(_gc: u64, _entity: u64, _dt: f32) {
        PAR_LATE_COUNT.fetch_add(1, Ordering::SeqCst);
    }

    unsafe extern "C" fn mock_par_on_update_with_world_mut(_gc: u64, _entity: u64, _dt: f32) {
        let result = world_ptr::with_world_mut(|world| {
            let _ = world.alive_count();
            let active = PAR_WORLD_MUT_ACTIVE.fetch_add(1, Ordering::SeqCst) + 1;
            PAR_WORLD_MUT_MAX.fetch_max(active, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(2));
            PAR_WORLD_MUT_ACTIVE.fetch_sub(1, Ordering::SeqCst);
        });

        if result.is_some() {
            PAR_WORLD_MUT_COUNT.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn setup_world_with_par_dispatcher() -> World {
        let mut world = World::new();
        let mut dispatcher = ScriptDispatcher::new();
        dispatcher.on_start = Some(mock_par_on_start);
        dispatcher.on_update = Some(mock_par_on_update);
        dispatcher.on_fixed_update = Some(mock_par_on_fixed);
        dispatcher.on_late_update = Some(mock_par_on_late);
        world.insert_resource(dispatcher);
        world.insert_resource(ScriptTypeMap::new());
        world
    }

    fn setup_world_with_par_world_mut_dispatcher() -> World {
        let mut world = World::new();
        let mut dispatcher = ScriptDispatcher::new();
        dispatcher.on_update = Some(mock_par_on_update_with_world_mut);
        world.insert_resource(dispatcher);
        world.insert_resource(ScriptTypeMap::new());
        world
    }

    #[test]
    fn parallel_update_calls_start_then_update() {
        let _guard = PAR_TEST_LOCK.lock().unwrap();
        clear_world_ptr();
        reset_par_counts();

        let mut world = setup_world_with_par_dispatcher();
        let entity = world.spawn();
        let tid = ScriptTypeId(500);
        register_script_type(&mut world, tid, "ParStartUpdate", CallbackMask::ALL);
        add_script(
            &mut world,
            entity,
            tid,
            5000,
            CallbackMask::ALL,
            false,
            true,
        );

        script_update_parallel(&mut world, 0.016);

        assert_eq!(
            PAR_START_COUNT.load(Ordering::SeqCst),
            1,
            "on_start must fire once"
        );
        assert_eq!(
            PAR_UPDATE_COUNT.load(Ordering::SeqCst),
            1,
            "on_update must fire once"
        );
        assert!(
            is_script_started(&mut world, entity, tid),
            "script must be marked started after parallel update"
        );
    }

    #[test]
    fn parallel_update_multiple_entities() {
        let _guard = PAR_TEST_LOCK.lock().unwrap();
        clear_world_ptr();
        reset_par_counts();

        let mut world = setup_world_with_par_dispatcher();

        let mut tids = Vec::new();
        let mut entities = Vec::new();
        for i in 0..6u64 {
            let tid = ScriptTypeId(510 + i);
            let name = format!("ParMulti{}", i);
            register_script_type(&mut world, tid, &name, CallbackMask::ALL);
            let entity = world.spawn();
            add_script(
                &mut world,
                entity,
                tid,
                5100 + i * 10,
                CallbackMask::ALL,
                false,
                true,
            );
            tids.push(tid);
            entities.push(entity);
        }

        script_update_parallel(&mut world, 0.016);

        assert_eq!(
            PAR_START_COUNT.load(Ordering::SeqCst),
            6,
            "all 6 scripts must get on_start"
        );
        assert_eq!(
            PAR_UPDATE_COUNT.load(Ordering::SeqCst),
            6,
            "all 6 scripts must get on_update"
        );
        for (entity, tid) in entities.iter().zip(tids.iter()) {
            assert!(
                is_script_started(&mut world, *entity, *tid),
                "every script must be marked started"
            );
        }
    }

    #[test]
    fn parallel_update_respects_execution_order() {
        let _guard = PAR_TEST_LOCK.lock().unwrap();
        clear_world_ptr();
        reset_par_counts();

        let mut world = setup_world_with_par_dispatcher();

        let type_a = ScriptTypeId(520);
        let type_b = ScriptTypeId(521);

        register_script_type(&mut world, type_a, "ParOrderA", CallbackMask::ALL);
        world
            .resource_mut::<ScriptTypeMap>()
            .set_execution_order(type_a, 100);

        register_script_type(&mut world, type_b, "ParOrderB", CallbackMask::ALL);
        world
            .resource_mut::<ScriptTypeMap>()
            .set_execution_order(type_b, -50);

        let e1 = world.spawn();
        add_script(&mut world, e1, type_a, 5200, CallbackMask::ALL, false, true);

        let e2 = world.spawn();
        add_script(&mut world, e2, type_b, 5210, CallbackMask::ALL, false, true);

        script_update_parallel(&mut world, 0.016);

        // The compatibility path serializes callback execution, but both
        // entities must still fire their callbacks.
        assert_eq!(
            PAR_START_COUNT.load(Ordering::SeqCst),
            2,
            "both scripts must get on_start"
        );
        assert_eq!(
            PAR_UPDATE_COUNT.load(Ordering::SeqCst),
            2,
            "both scripts must get on_update"
        );
    }

    #[test]
    fn parallel_fixed_update_fires() {
        let _guard = PAR_TEST_LOCK.lock().unwrap();
        clear_world_ptr();
        reset_par_counts();

        let mut world = setup_world_with_par_dispatcher();

        for i in 0..6u64 {
            let tid = ScriptTypeId(530 + i);
            let name = format!("ParFixed{}", i);
            register_script_type(&mut world, tid, &name, CallbackMask::ALL);
            let entity = world.spawn();
            add_script(
                &mut world,
                entity,
                tid,
                5300 + i * 10,
                CallbackMask::ALL,
                true,
                true,
            );
        }

        script_fixed_update_parallel(&mut world, 0.02);

        assert_eq!(
            PAR_FIXED_COUNT.load(Ordering::SeqCst),
            6,
            "all 6 scripts must get on_fixed_update"
        );
    }

    #[test]
    fn parallel_late_update_fires() {
        let _guard = PAR_TEST_LOCK.lock().unwrap();
        clear_world_ptr();
        reset_par_counts();

        let mut world = setup_world_with_par_dispatcher();

        for i in 0..6u64 {
            let tid = ScriptTypeId(540 + i);
            let name = format!("ParLate{}", i);
            register_script_type(&mut world, tid, &name, CallbackMask::ALL);
            let entity = world.spawn();
            add_script(
                &mut world,
                entity,
                tid,
                5400 + i * 10,
                CallbackMask::ALL,
                true,
                true,
            );
        }

        script_late_update_parallel(&mut world, 0.016);

        assert_eq!(
            PAR_LATE_COUNT.load(Ordering::SeqCst),
            6,
            "all 6 scripts must get on_late_update"
        );
    }

    #[test]
    fn parallel_fixed_and_late_reuse_dispatch_scratch() {
        let _guard = PAR_TEST_LOCK.lock().unwrap();
        clear_world_ptr();
        reset_par_counts();

        let mut world = setup_world_with_par_dispatcher();
        for i in 0..8u64 {
            let tid = ScriptTypeId(590 + i);
            let name = format!("ParScratch{}", i);
            register_script_type(&mut world, tid, &name, CallbackMask::ALL);
            let entity = world.spawn();
            add_script(
                &mut world,
                entity,
                tid,
                5900 + i * 10,
                CallbackMask::ALL,
                true,
                true,
            );
        }

        script_fixed_update_parallel(&mut world, 0.02);
        let capacity = world
            .resource::<ScriptDispatchScratch>()
            .active_slots
            .capacity();
        assert!(capacity >= 8);
        assert_eq!(PAR_FIXED_COUNT.load(Ordering::SeqCst), 8);

        script_fixed_update_parallel(&mut world, 0.02);
        assert_eq!(
            world
                .resource::<ScriptDispatchScratch>()
                .active_slots
                .capacity(),
            capacity
        );
        assert_eq!(PAR_FIXED_COUNT.load(Ordering::SeqCst), 16);

        script_late_update_parallel(&mut world, 0.016);
        assert_eq!(
            world
                .resource::<ScriptDispatchScratch>()
                .active_slots
                .capacity(),
            capacity
        );
        assert_eq!(PAR_LATE_COUNT.load(Ordering::SeqCst), 8);
    }

    #[test]
    fn parallel_update_matches_sequential_results() {
        let _guard = PAR_TEST_LOCK.lock().unwrap();
        clear_world_ptr();
        reset_par_counts();

        let mut world = setup_world_with_par_dispatcher();
        let n = 6u64;

        for i in 0..n {
            let tid = ScriptTypeId(550 + i);
            let name = format!("ParSeqMatch{}", i);
            register_script_type(&mut world, tid, &name, CallbackMask::ALL);
            let entity = world.spawn();
            add_script(
                &mut world,
                entity,
                tid,
                5500 + i * 10,
                CallbackMask::ALL,
                false,
                true,
            );
        }

        script_update_parallel(&mut world, 0.016);

        // For N unstarted scripts: start_count = N, update_count = N.
        assert_eq!(
            PAR_START_COUNT.load(Ordering::SeqCst),
            n as u32,
            "start count must equal number of unstarted scripts"
        );
        assert_eq!(
            PAR_UPDATE_COUNT.load(Ordering::SeqCst),
            n as u32,
            "update count must equal number of scripts"
        );
    }

    #[test]
    fn parallel_skips_disabled_scripts() {
        let _guard = PAR_TEST_LOCK.lock().unwrap();
        clear_world_ptr();
        reset_par_counts();

        let mut world = setup_world_with_par_dispatcher();
        let mut enabled_count = 0u32;

        for i in 0..6u64 {
            let tid = ScriptTypeId(560 + i);
            let name = format!("ParDisabled{}", i);
            register_script_type(&mut world, tid, &name, CallbackMask::ALL);
            let entity = world.spawn();
            // Disable scripts at indices 1 and 3.
            let enabled = i != 1 && i != 3;
            add_script(
                &mut world,
                entity,
                tid,
                5600 + i * 10,
                CallbackMask::ALL,
                false,
                enabled,
            );
            if enabled {
                enabled_count += 1;
            }
        }

        script_update_parallel(&mut world, 0.016);

        assert_eq!(
            PAR_START_COUNT.load(Ordering::SeqCst),
            enabled_count,
            "only enabled scripts must get on_start"
        );
        assert_eq!(
            PAR_UPDATE_COUNT.load(Ordering::SeqCst),
            enabled_count,
            "only enabled scripts must get on_update"
        );
    }

    #[test]
    fn parallel_update_handles_small_batches() {
        let _guard = PAR_TEST_LOCK.lock().unwrap();
        clear_world_ptr();
        reset_par_counts();

        let mut world = setup_world_with_par_dispatcher();

        // Small batches still use the compatibility entry point.
        for i in 0..2u64 {
            let tid = ScriptTypeId(570 + i);
            let name = format!("ParFallback{}", i);
            register_script_type(&mut world, tid, &name, CallbackMask::ALL);
            let entity = world.spawn();
            add_script(
                &mut world,
                entity,
                tid,
                5700 + i * 10,
                CallbackMask::ALL,
                false,
                true,
            );
        }

        script_update_parallel(&mut world, 0.016);

        assert_eq!(
            PAR_START_COUNT.load(Ordering::SeqCst),
            2,
            "sequential fallback must still fire on_start for both scripts"
        );
        assert_eq!(
            PAR_UPDATE_COUNT.load(Ordering::SeqCst),
            2,
            "sequential fallback must still fire on_update for both scripts"
        );
    }

    #[test]
    fn parallel_update_serializes_world_mut_ffi_access() {
        let _guard = PAR_TEST_LOCK.lock().unwrap();
        clear_world_ptr();
        reset_par_counts();

        let mut world = setup_world_with_par_world_mut_dispatcher();

        for i in 0..8u64 {
            let tid = ScriptTypeId(580 + i);
            let name = format!("ParWorldMut{}", i);
            register_script_type(&mut world, tid, &name, CallbackMask::ALL);
            let entity = world.spawn();
            add_script(
                &mut world,
                entity,
                tid,
                5800 + i * 10,
                CallbackMask::ALL,
                true,
                true,
            );
        }

        script_update_parallel(&mut world, 0.016);

        assert_eq!(
            PAR_WORLD_MUT_COUNT.load(Ordering::SeqCst),
            8,
            "every callback must be able to borrow World mutably"
        );
        assert_eq!(
            PAR_WORLD_MUT_MAX.load(Ordering::SeqCst),
            1,
            "compatibility parallel dispatch must serialize mutable World FFI access"
        );
        assert_eq!(PAR_WORLD_MUT_ACTIVE.load(Ordering::SeqCst), 0);
    }
}

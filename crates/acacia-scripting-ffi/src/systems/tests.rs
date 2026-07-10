use std::alloc::Layout;
use std::cell::{Cell, RefCell};

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::world::World;
use acacia_scripting_core::dispatch::{
    ScriptBatchEntry, BATCH_FLAG_INVOKE, BATCH_FLAG_START, BATCH_FLAG_SYNC_IN, BATCH_FLAG_SYNC_OUT,
    BATCH_PHASE_FIXED_UPDATE, BATCH_PHASE_LATE_UPDATE, BATCH_PHASE_UPDATE,
};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::script_fatal;
use acacia_scripting_core::script_host::{CallbackMask, GCHandle, ScriptTypeId};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;

use super::slots::ScriptDispatchScratch;
use super::*;
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::ffi::world_ptr::{self, clear_world_ptr};

// ---------------------------------------------------------------------------
// Mock managed batch loop.
//
// `mock_dispatch_batch` is a faithful Rust port of the managed
// `ScriptBridge.InvokeDispatchBatch` four-pass loop (sync-in, Start, phase
// callback, sync-out): same flag gating, same overlay bracketing around Start
// and the phase callback, same frame bracketing around the whole batch, and
// the same fatal-stops-batch early return (`GuardWithFatalSignal` returning
// true maps to `script_fatal::is_pending()` flipping after a callback). The
// per-script behaviors are injected through thread-local hook cells so each
// test observes exactly what the managed loop would have dispatched.
// ---------------------------------------------------------------------------

type LifecycleHook = fn(u64, u64);
type PhaseHook = fn(u64, u64, f32);
type SyncHook = fn(u64, *mut u8, u32);

thread_local! {
    static HOOK_START: Cell<Option<LifecycleHook>> = const { Cell::new(None) };
    static HOOK_UPDATE: Cell<Option<PhaseHook>> = const { Cell::new(None) };
    static HOOK_FIXED: Cell<Option<PhaseHook>> = const { Cell::new(None) };
    static HOOK_LATE: Cell<Option<PhaseHook>> = const { Cell::new(None) };
    static HOOK_SYNC_FROM: Cell<Option<SyncHook>> = const { Cell::new(None) };
    static HOOK_SYNC_TO: Cell<Option<SyncHook>> = const { Cell::new(None) };
    /// One record per managed crossing: (phase, entry count). This is the
    /// crossing-count evidence: one entry per dispatched phase, regardless of
    /// how many scripts are live.
    static BATCH_CALLS: RefCell<Vec<(u32, i32)>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "C" fn mock_dispatch_batch(
    entries: *const ScriptBatchEntry,
    count: i32,
    phase: u32,
    delta_time: f32,
) {
    BATCH_CALLS.with(|v| v.borrow_mut().push((phase, count)));
    let entries = if entries.is_null() || count <= 0 {
        &[]
    } else {
        std::slice::from_raw_parts(entries, count as usize)
    };
    // The managed loop opens the frame-scope caches before any per-script work
    // and closes them in a `finally`, so the close runs even when a fatal
    // stops the batch early.
    mock_frame_begin();
    mock_batch_passes(entries, phase, delta_time);
    mock_frame_end();
}

fn mock_batch_passes(entries: &[ScriptBatchEntry], phase: u32, delta_time: f32) {
    // Pass 1: sync ECS field blobs into managed fields.
    for e in entries {
        if e.flags & BATCH_FLAG_SYNC_IN != 0 {
            if let Some(f) = HOOK_SYNC_FROM.with(|h| h.get()) {
                f(e.gc_handle, e.blob_ptr, e.blob_size);
            }
            if script_fatal::is_pending() {
                return;
            }
        }
    }

    // Pass 2 (Update phase only): Start unstarted scripts.
    if phase == BATCH_PHASE_UPDATE {
        for e in entries {
            if e.flags & BATCH_FLAG_START != 0 {
                script_commands::begin_script_overlay();
                if let Some(f) = HOOK_START.with(|h| h.get()) {
                    f(e.gc_handle, e.entity_bits);
                }
                script_commands::end_script_overlay();
                if script_fatal::is_pending() {
                    return;
                }
            }
        }
    }

    // Pass 3: the phase callback.
    for e in entries {
        if e.flags & BATCH_FLAG_INVOKE != 0 {
            script_commands::begin_script_overlay();
            match phase {
                BATCH_PHASE_UPDATE => {
                    if let Some(f) = HOOK_UPDATE.with(|h| h.get()) {
                        f(e.gc_handle, e.entity_bits, delta_time);
                    }
                }
                BATCH_PHASE_FIXED_UPDATE => {
                    if let Some(f) = HOOK_FIXED.with(|h| h.get()) {
                        f(e.gc_handle, e.entity_bits, delta_time);
                    }
                }
                BATCH_PHASE_LATE_UPDATE => {
                    if let Some(f) = HOOK_LATE.with(|h| h.get()) {
                        f(e.gc_handle, e.entity_bits, delta_time);
                    }
                }
                _ => {}
            }
            script_commands::end_script_overlay();
            if script_fatal::is_pending() {
                return;
            }
        }
    }

    // Pass 4: sync managed fields back into the ECS field blobs.
    for e in entries {
        if e.flags & BATCH_FLAG_SYNC_OUT != 0 {
            if let Some(f) = HOOK_SYNC_TO.with(|h| h.get()) {
                f(e.gc_handle, e.blob_ptr, e.blob_size);
            }
            if script_fatal::is_pending() {
                return;
            }
        }
    }
}

fn batch_calls() -> Vec<(u32, i32)> {
    BATCH_CALLS.with(|v| v.borrow().clone())
}

// ---------------------------------------------------------------------------
// Counters and default hooks.
// ---------------------------------------------------------------------------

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
    BATCH_CALLS.with(|v| v.borrow_mut().clear());
}

fn install_counting_hooks() {
    HOOK_START.with(|h| h.set(Some(hook_count_start)));
    HOOK_UPDATE.with(|h| h.set(Some(hook_count_update)));
    HOOK_FIXED.with(|h| h.set(Some(hook_count_fixed)));
    HOOK_LATE.with(|h| h.set(Some(hook_count_late)));
    HOOK_SYNC_FROM.with(|h| h.set(None));
    HOOK_SYNC_TO.with(|h| h.set(None));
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

fn hook_count_start(_gc: u64, _entity: u64) {
    record_callback_frame_presence();
    START_COUNT.with(|c| c.set(c.get() + 1));
}

fn hook_count_update(_gc: u64, _entity: u64, _dt: f32) {
    record_callback_frame_presence();
    UPDATE_COUNT.with(|c| c.set(c.get() + 1));
}

fn hook_count_fixed(_gc: u64, _entity: u64, _dt: f32) {
    record_callback_frame_presence();
    FIXED_COUNT.with(|c| c.set(c.get() + 1));
}

fn hook_count_late(_gc: u64, _entity: u64, _dt: f32) {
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

fn mock_frame_begin() {
    FRAME_BEGIN_COUNT.with(|c| c.set(c.get() + 1));
    FRAME_DEPTH.with(|c| c.set(c.get() + 1));
}

fn mock_frame_end() {
    FRAME_END_COUNT.with(|c| c.set(c.get() + 1));
    FRAME_DEPTH.with(|c| c.set(c.get().saturating_sub(1)));
}

unsafe extern "C" fn mock_begin_script_frame() {
    mock_frame_begin();
}

unsafe extern "C" fn mock_end_script_frame() {
    mock_frame_end();
}

// ---------------------------------------------------------------------------
// World setup helpers.
// ---------------------------------------------------------------------------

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
    world
        .resource_mut::<ScriptTypeMap>()
        .register(script_type_id, name.to_owned(), mask, comp_id);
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
    install_counting_hooks();
    let mut world = World::new();
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.dispatch_batch = Some(mock_dispatch_batch);
    dispatcher.on_enable = Some(mock_on_enable);
    dispatcher.on_disable = Some(mock_on_disable);
    world.insert_resource(dispatcher);
    world.insert_resource(ScriptTypeMap::new());
    world
}

// ---------------------------------------------------------------------------
// Dispatch behavior.
// ---------------------------------------------------------------------------

#[test]
fn script_update_brackets_all_callbacks_with_one_managed_frame() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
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
    assert_eq!(
        batch_calls(),
        vec![(BATCH_PHASE_UPDATE, 2)],
        "two scripts must share ONE managed crossing"
    );
}

#[test]
fn steady_state_makes_one_crossing_per_phase() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    for i in 0..3u64 {
        let tid = ScriptTypeId(900 + i);
        let name = format!("Steady{i}");
        register_script_type(&mut world, tid, &name, CallbackMask::ALL);
        let entity = world.spawn();
        add_script(
            &mut world,
            entity,
            tid,
            9000 + i * 10,
            CallbackMask::ALL,
            true,
            true,
        );
    }

    script_update(&mut world, 0.016);
    script_fixed_update(&mut world, 0.02);
    script_late_update(&mut world, 0.016);

    assert_eq!(
        batch_calls(),
        vec![
            (BATCH_PHASE_UPDATE, 3),
            (BATCH_PHASE_FIXED_UPDATE, 3),
            (BATCH_PHASE_LATE_UPDATE, 3),
        ],
        "steady state is exactly one managed crossing per phase, independent of script count"
    );
    assert_eq!(update_count(), 3);
    assert_eq!(fixed_count(), 3);
    assert_eq!(late_count(), 3);
}

#[test]
fn batch_entries_are_cleared_after_every_crossing() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    let tid = ScriptTypeId(910);
    register_script_type(&mut world, tid, "ClearedEntries", CallbackMask::ALL);
    let entity = world.spawn();
    add_script(&mut world, entity, tid, 9100, CallbackMask::ALL, true, true);

    script_update(&mut world, 0.016);
    assert!(
        world
            .resource::<ScriptDispatchScratch>()
            .batch_entries
            .is_empty(),
        "no stale blob pointers may survive past the crossing"
    );

    script_fixed_update(&mut world, 0.02);
    assert!(world
        .resource::<ScriptDispatchScratch>()
        .batch_entries
        .is_empty());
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
fn active_transitions_steady_state_makes_no_managed_crossings() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    {
        let dispatcher = world.resource_mut::<ScriptDispatcher>();
        dispatcher.begin_script_frame = Some(mock_begin_script_frame);
        dispatcher.end_script_frame = Some(mock_end_script_frame);
    }
    world.register_component::<acacia_ecs::Disabled>("Disabled");
    world.register_component::<acacia_ecs::DisabledByParent>("DisabledByParent");
    let entity = world.spawn();
    let tid = ScriptTypeId(41);
    register_script_type(&mut world, tid, "ActiveSteady", CallbackMask::ALL);
    add_script(&mut world, entity, tid, 410, CallbackMask::ALL, true, true);

    // Baseline pass plus two steady-state passes: no transition fires, so the
    // managed frame guard must never be entered.
    script_active_transitions(&mut world);
    script_active_transitions(&mut world);
    script_active_transitions(&mut world);
    assert_eq!(
        frame_begin_count(),
        0,
        "steady-state active transitions must make zero managed crossings"
    );

    // A real transition still brackets its callbacks with the managed frame.
    world.set_active(entity, false);
    script_active_transitions(&mut world);
    assert_eq!(disable_count(), 1);
    assert_eq!(frame_begin_count(), 1);
    assert_eq!(frame_end_count(), 1);
    assert_eq!(callbacks_inside_frame(), 1);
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
    assert!(
        !is_script_started(&mut world, entity, tid),
        "disabled script must not be marked started"
    );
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
fn script_late_update_noop_when_no_dispatcher() {
    clear_world_ptr();
    reset_counts();
    install_counting_hooks();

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
        "no dispatch_batch callback should not increment counter"
    );
    assert!(
        batch_calls().is_empty(),
        "no crossing may happen without a batch dispatcher"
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
    reset_counts();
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

// ---------------------------------------------------------------------------
// Execution order.
// ---------------------------------------------------------------------------

thread_local! {
    static UPDATE_ORDER: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

fn reset_update_order() {
    UPDATE_ORDER.with(|v| v.borrow_mut().clear());
}

fn get_update_order() -> Vec<u64> {
    UPDATE_ORDER.with(|v| v.borrow().clone())
}

fn hook_update_tracking(gc: u64, _entity: u64, _dt: f32) {
    UPDATE_ORDER.with(|v| v.borrow_mut().push(gc));
    UPDATE_COUNT.with(|c| c.set(c.get() + 1));
}

#[test]
fn script_update_respects_execution_order() {
    clear_world_ptr();
    reset_counts();
    reset_update_order();

    let mut world = setup_world_with_dispatcher();
    HOOK_UPDATE.with(|h| h.set(Some(hook_update_tracking)));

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
fn script_update_respects_global_execution_order_across_entities() {
    clear_world_ptr();
    reset_counts();
    reset_update_order();

    let mut world = setup_world_with_dispatcher();
    HOOK_UPDATE.with(|h| h.set(Some(hook_update_tracking)));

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

    script_update(&mut world, 0.016);

    assert_eq!(
        get_update_order(),
        vec![1000, 2000, 1100],
        "the batch must not order a later script ahead of another entity's earlier script",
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

// ---------------------------------------------------------------------------
// [Sync] field synchronization.
// ---------------------------------------------------------------------------

thread_local! {
    static SYNC_FROM_COUNT: Cell<u32> = const { Cell::new(0) };
    static SYNC_TO_COUNT: Cell<u32> = const { Cell::new(0) };
    static SYNC_ORDER: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

fn hook_sync_from(_gc: u64, _ptr: *mut u8, _sz: u32) {
    SYNC_FROM_COUNT.with(|c| c.set(c.get() + 1));
    SYNC_ORDER.with(|v| v.borrow_mut().push("sync_from"));
}

fn hook_sync_to(_gc: u64, _ptr: *mut u8, _sz: u32) {
    SYNC_TO_COUNT.with(|c| c.set(c.get() + 1));
    SYNC_ORDER.with(|v| v.borrow_mut().push("sync_to"));
}

fn hook_update_sync_order(_gc: u64, _entity: u64, _dt: f32) {
    UPDATE_COUNT.with(|c| c.set(c.get() + 1));
    SYNC_ORDER.with(|v| v.borrow_mut().push("update"));
}

fn hook_fixed_sync_order(_gc: u64, _entity: u64, _dt: f32) {
    FIXED_COUNT.with(|c| c.set(c.get() + 1));
    SYNC_ORDER.with(|v| v.borrow_mut().push("fixed_update"));
}

fn hook_late_sync_order(_gc: u64, _entity: u64, _dt: f32) {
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
    let world = setup_world_with_dispatcher();
    HOOK_UPDATE.with(|h| h.set(Some(hook_update_sync_order)));
    HOOK_FIXED.with(|h| h.set(Some(hook_fixed_sync_order)));
    HOOK_LATE.with(|h| h.set(Some(hook_late_sync_order)));
    HOOK_SYNC_FROM.with(|h| h.set(Some(hook_sync_from)));
    HOOK_SYNC_TO.with(|h| h.set(Some(hook_sync_to)));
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
fn sync_skips_from_but_fires_to_on_first_frame() {
    clear_world_ptr();
    reset_counts();
    reset_sync_counts();

    let mut world = setup_world_with_sync_dispatcher();
    let tid = ScriptTypeId(306);
    register_script_type(&mut world, tid, "SyncFirstFrame", CallbackMask::ALL);
    let blob_comp_id = register_field_blob(&mut world, tid, 8);

    let entity = world.spawn();
    add_script(
        &mut world,
        entity,
        tid,
        3060,
        CallbackMask::ALL,
        false,
        true,
    );
    add_field_blob(&mut world, entity, blob_comp_id, 8);

    script_update(&mut world, 0.016);

    // A script starting this frame must not read the blob before Start, but
    // its post-callback field state must land in ECS.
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
    assert_eq!(get_sync_order(), vec!["update", "sync_to"]);
    assert!(is_script_started(&mut world, entity, tid));

    // Second frame: fully started, sync brackets the callback.
    reset_sync_counts();
    script_update(&mut world, 0.016);
    assert_eq!(get_sync_order(), vec!["sync_from", "update", "sync_to"]);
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

#[test]
fn script_update_preserves_phase_wide_sync_ordering() {
    clear_world_ptr();
    reset_counts();
    reset_sync_counts();

    let mut world = setup_world_with_sync_dispatcher();
    let first = ScriptTypeId(404);
    let second = ScriptTypeId(405);
    register_script_type(&mut world, first, "SyncOrderFirst", CallbackMask::ALL);
    register_script_type(&mut world, second, "SyncOrderSecond", CallbackMask::ALL);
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

    script_update(&mut world, 0.016);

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
        "the batch must preserve the SyncIn -> Dispatch -> SyncOut phase ordering",
    );
}

// ---------------------------------------------------------------------------
// Callbacks re-entering the World through the FFI.
// ---------------------------------------------------------------------------

thread_local! {
    static WORLD_MUT_COUNT: Cell<u32> = const { Cell::new(0) };
}

fn hook_update_with_world_mut(_gc: u64, _entity: u64, _dt: f32) {
    let result = world_ptr::with_world_mut(|world| {
        let _ = world.alive_count();
    });
    if result.is_some() {
        WORLD_MUT_COUNT.with(|c| c.set(c.get() + 1));
    }
}

#[test]
fn batched_callbacks_can_borrow_world_mut_through_ffi() {
    clear_world_ptr();
    reset_counts();
    WORLD_MUT_COUNT.with(|c| c.set(0));

    let mut world = setup_world_with_dispatcher();
    HOOK_UPDATE.with(|h| h.set(Some(hook_update_with_world_mut)));

    for i in 0..8u64 {
        let tid = ScriptTypeId(580 + i);
        let name = format!("WorldMut{i}");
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

    script_update(&mut world, 0.016);

    assert_eq!(
        WORLD_MUT_COUNT.with(|c| c.get()),
        8,
        "every batched callback must be able to borrow World mutably via the FFI"
    );
}

#[test]
fn fixed_and_late_reuse_dispatch_scratch() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    for i in 0..8u64 {
        let tid = ScriptTypeId(590 + i);
        let name = format!("Scratch{i}");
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

    script_fixed_update(&mut world, 0.02);
    let capacity = world
        .resource::<ScriptDispatchScratch>()
        .active_slots
        .capacity();
    assert!(capacity >= 8);
    assert_eq!(fixed_count(), 8);

    script_fixed_update(&mut world, 0.02);
    assert_eq!(
        world
            .resource::<ScriptDispatchScratch>()
            .active_slots
            .capacity(),
        capacity
    );
    assert_eq!(fixed_count(), 16);

    script_late_update(&mut world, 0.016);
    assert_eq!(
        world
            .resource::<ScriptDispatchScratch>()
            .active_slots
            .capacity(),
        capacity
    );
    assert_eq!(late_count(), 8);
}

#[test]
fn sequential_dispatch_is_split_from_systems_root() {
    let systems_src = include_str!("../systems.rs");
    let sequential_src = include_str!("sequential.rs");

    assert!(
        systems_src.contains("mod sequential;"),
        "systems root must register a focused sequential module"
    );
    assert!(
        systems_src.contains("pub use sequential::{"),
        "systems root must re-export sequential lifecycle entry points"
    );
    for token in [
        "pub fn script_update(",
        "pub fn script_active_transitions(",
        "pub fn script_fixed_update(",
        "pub fn script_late_update(",
        "pub fn script_swap_events(",
        "fn flush_script_commands(",
    ] {
        assert!(
            sequential_src.contains(token),
            "sequential module must own `{token}`"
        );
        assert!(
            !systems_src.contains(token),
            "systems root must not own `{token}`"
        );
    }
}

// ---------------------------------------------------------------------------
// Fatal channel.
// ---------------------------------------------------------------------------

thread_local! {
    static FATAL_UPDATE_COUNT: Cell<u32> = const { Cell::new(0) };
}

/// Update hook that reports an engine-access fatal on every call, mirroring
/// what `ScriptBridge.GuardWithFatalSignal` does when a woven accessor throws
/// `EngineAccessException`.
fn hook_update_reports_fatal(_gc: u64, entity_bits: u64, _dt: f32) {
    FATAL_UPDATE_COUNT.with(|c| c.set(c.get() + 1));
    script_fatal::report(script_fatal::EngineAccessFatal {
        violation: script_fatal::EngineAccessViolation::DeadEntity,
        entity_bits,
        script_type_id: 0,
        message: "test callback reported an engine-access fatal".to_owned(),
    });
}

/// A fatal reported from a script callback must halt dispatch before the next
/// script's callback runs: the managed batch loop stops after the reporting
/// callback (guard signalled a fatal), and the native caller's
/// `bail_if_fatal` panics after the crossing returns. Exactly one callback
/// executes even though two enabled scripts are scheduled -- the charter's
/// "no further callbacks after a fatal report within that dispatch window"
/// guarantee, exercised end-to-end through `script_update`.
#[test]
fn fatal_report_halts_dispatch_before_next_callback() {
    clear_world_ptr();
    reset_counts();
    script_fatal::clear();
    FATAL_UPDATE_COUNT.with(|c| c.set(0));

    let mut world = setup_world_with_dispatcher();
    HOOK_UPDATE.with(|h| h.set(Some(hook_update_reports_fatal)));
    let tid = ScriptTypeId(1);
    register_script_type(
        &mut world,
        tid,
        "FatalTest",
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

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        script_update(&mut world, 0.016);
    }));

    assert!(
        result.is_err(),
        "a reported fatal must panic out of the dispatch loop"
    );
    assert_eq!(
        FATAL_UPDATE_COUNT.with(|c| c.get()),
        1,
        "no further script callback runs after a fatal is reported"
    );
    assert!(
        !script_fatal::is_pending(),
        "the panic path consumes the record, leaving the thread-local clean"
    );

    clear_world_ptr();
    script_fatal::clear();
}

/// A fatal reported during the Start pass must panic out BEFORE any script is
/// marked started, matching the per-script path (the marking loop never ran
/// when a fatal bailed dispatch).
#[test]
fn fatal_during_start_leaves_scripts_unstarted() {
    clear_world_ptr();
    reset_counts();
    script_fatal::clear();
    FATAL_UPDATE_COUNT.with(|c| c.set(0));

    fn hook_start_reports_fatal(_gc: u64, entity_bits: u64) {
        script_fatal::report(script_fatal::EngineAccessFatal {
            violation: script_fatal::EngineAccessViolation::DeadEntity,
            entity_bits,
            script_type_id: 0,
            message: "start reported an engine-access fatal".to_owned(),
        });
    }

    let mut world = setup_world_with_dispatcher();
    HOOK_START.with(|h| h.set(Some(hook_start_reports_fatal)));
    let tid = ScriptTypeId(2);
    register_script_type(&mut world, tid, "FatalStart", CallbackMask::ALL);
    let entity = world.spawn();
    add_script(&mut world, entity, tid, 200, CallbackMask::ALL, false, true);

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        script_update(&mut world, 0.016);
    }));

    assert!(result.is_err(), "the pending fatal must panic the dispatch");
    assert!(
        !is_script_started(&mut world, entity, tid),
        "a fatal during Start must leave the script unstarted, exactly like the per-script path"
    );

    clear_world_ptr();
    script_fatal::clear();
}

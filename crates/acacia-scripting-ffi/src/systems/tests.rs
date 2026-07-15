use std::cell::{Cell, RefCell};

use acacia_core::Entity;
use acacia_ecs::world::World;
use acacia_scripting_core::script_commands;
use acacia_scripting_core::script_fatal;
use acacia_scripting_core::script_host::{CallbackMask, GCHandle, ScriptTypeId};
use acacia_scripting_core::script_packet::{
    DispatchAttachmentEntry, DispatchControlRecord, DispatchLifecycleEntry, DispatchPhaseEntry,
    DispatchPhaseRecord, Opcode, PacketHeader, PacketStatus, PacketView, ScriptDispatchControl,
    ScriptDispatchPhase, ScriptStorageEpoch, WireResult, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES,
    PHASE_ENTRY_FLAG_INVOKE, PHASE_ENTRY_FLAG_START,
};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{ManagedScriptEntry, ManagedScriptStore};

use super::slots::ScriptDispatchScratch;
use super::*;
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::ffi::world_ptr::{self, clear_world_ptr};

// ---------------------------------------------------------------------------
// Mock managed batch loop.
//
// `mock_dispatch_packet` is a faithful Rust port of the managed packet
// phase/control loops (Start, then phase callback):
// same flag gating, same overlay bracketing around Start
// and the phase callback, same frame bracketing around the whole batch, and
// the same fatal-stops-batch early return (`GuardWithFatalSignal` returning
// true maps to `script_fatal::is_pending()` flipping after a callback). The
// per-script behaviors are injected through thread-local hook cells so each
// test observes exactly what the managed loop would have dispatched.
// ---------------------------------------------------------------------------

type LifecycleHook = fn(u64, u64);
type PhaseHook = fn(u64, u64, f32);

const PHASE_UPDATE: u32 = 0;
const PHASE_FIXED_UPDATE: u32 = 1;
const PHASE_LATE_UPDATE: u32 = 2;
const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;

thread_local! {
    static HOOK_START: Cell<Option<LifecycleHook>> = const { Cell::new(None) };
    static HOOK_UPDATE: Cell<Option<PhaseHook>> = const { Cell::new(None) };
    static HOOK_FIXED: Cell<Option<PhaseHook>> = const { Cell::new(None) };
    static HOOK_LATE: Cell<Option<PhaseHook>> = const { Cell::new(None) };
    /// One record per managed crossing: (phase, entry count). This is the
    /// crossing-count evidence: one entry per dispatched phase, regardless of
    /// how many scripts are live.
    static BATCH_CALLS: RefCell<Vec<(u32, i32)>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "C" fn mock_dispatch_packet(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    if packet_ptr.is_null() || packet_len < PACKET_HEADER_BYTES as u32 {
        return u32::from(PacketStatus::InvalidPacket);
    }
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request_header = match PacketHeader::decode(packet) {
        Ok(header) => header,
        Err(_) => return u32::from(PacketStatus::InvalidPacket),
    };
    let status = match PacketView::decode_request(packet) {
        Ok(view) => match view.header().opcode {
            Opcode::DispatchPhase => mock_dispatch_phase(&view),
            Opcode::DispatchControl => mock_dispatch_controls(&view),
            _ => Err(
                acacia_scripting_core::script_packet::WireError::InvalidSemantics(
                    "test dispatcher received a non-dispatch opcode",
                ),
            ),
        }
        .map_or(PacketStatus::InvalidPacket, |()| PacketStatus::Ok),
        Err(_) => PacketStatus::InvalidPacket,
    };

    packet.fill(0);
    let response = PacketHeader {
        opcode: request_header.opcode,
        flags: PACKET_FLAG_RESPONSE,
        status,
        used_bytes: PACKET_HEADER_BYTES as u32,
        required_bytes: PACKET_HEADER_BYTES as u32,
        record_count: 0,
        records_offset: 0,
        payload_offset: 0,
        payload_length: 0,
        request_id: request_header.request_id,
        transaction_id: 0,
        storage_epoch: request_header.storage_epoch,
    };
    if response.encode(packet).is_err() {
        return u32::from(PacketStatus::Internal);
    }
    u32::from(status)
}

fn mock_dispatch_phase(view: &PacketView<'_>) -> WireResult<()> {
    view.validate_top_level::<DispatchPhaseRecord>()?;
    let header = view.header();
    let phase = view.records::<DispatchPhaseRecord>(header.records_offset, 1, "test phase")?[0];
    let entries = view.records::<DispatchPhaseEntry>(
        phase.entries_offset,
        phase.entry_count,
        "test phase entries",
    )?;
    phase.validate_entries(&entries)?;
    let phase_number = u32::from(u16::from(phase.phase));
    BATCH_CALLS.with(|calls| {
        calls.borrow_mut().push((
            phase_number,
            i32::try_from(entries.len()).expect("test phase entry count exceeds i32"),
        ));
    });
    mock_frame_begin();
    mock_phase_passes(&entries, phase.phase, phase.delta_seconds);
    mock_frame_end();
    Ok(())
}

fn mock_phase_passes(entries: &[DispatchPhaseEntry], phase: ScriptDispatchPhase, delta_time: f32) {
    if phase == ScriptDispatchPhase::Update {
        for e in entries {
            if e.flags & PHASE_ENTRY_FLAG_START != 0 {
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

    for e in entries {
        if e.flags & PHASE_ENTRY_FLAG_INVOKE != 0 {
            script_commands::begin_script_overlay();
            match phase {
                ScriptDispatchPhase::Update => {
                    if let Some(f) = HOOK_UPDATE.with(|h| h.get()) {
                        f(e.gc_handle, e.entity_bits, delta_time);
                    }
                }
                ScriptDispatchPhase::FixedUpdate => {
                    if let Some(f) = HOOK_FIXED.with(|h| h.get()) {
                        f(e.gc_handle, e.entity_bits, delta_time);
                    }
                }
                ScriptDispatchPhase::LateUpdate => {
                    if let Some(f) = HOOK_LATE.with(|h| h.get()) {
                        f(e.gc_handle, e.entity_bits, delta_time);
                    }
                }
            }
            script_commands::end_script_overlay();
            if script_fatal::is_pending() {
                return;
            }
        }
    }
}

fn mock_dispatch_controls(view: &PacketView<'_>) -> WireResult<()> {
    view.validate_top_level::<DispatchControlRecord>()?;
    let header = view.header();
    let controls = view.records::<DispatchControlRecord>(
        header.records_offset,
        header.record_count,
        "test controls",
    )?;
    for control in controls {
        match control.control {
            ScriptDispatchControl::BeginFrame => mock_frame_begin(),
            ScriptDispatchControl::EndFrame => mock_frame_end(),
            ScriptDispatchControl::Enable | ScriptDispatchControl::Disable => {
                let entries = view.records::<DispatchLifecycleEntry>(
                    control.entries_offset,
                    control.entry_count,
                    "test lifecycle entries",
                )?;
                for entry in entries {
                    if control.control == ScriptDispatchControl::Enable {
                        mock_on_enable(entry.gc_handle, entry.entity_bits);
                    } else {
                        mock_on_disable(entry.gc_handle, entry.entity_bits);
                    }
                }
            }
            ScriptDispatchControl::Awake
            | ScriptDispatchControl::Destroy
            | ScriptDispatchControl::RetireReferences
            | ScriptDispatchControl::PumpEvents
            | ScriptDispatchControl::Collision3D
            | ScriptDispatchControl::Trigger3D
            | ScriptDispatchControl::Collision2D
            | ScriptDispatchControl::Trigger2D
            | ScriptDispatchControl::EntityDestroyed => {}
            ScriptDispatchControl::BindAttachment => {
                view.records::<DispatchAttachmentEntry>(
                    control.entries_offset,
                    control.entry_count,
                    "test attachment entries",
                )?;
            }
        }
    }
    Ok(())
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

fn mock_on_enable(_gc: u64, _entity: u64) {
    record_callback_frame_presence();
    ENABLE_COUNT.with(|c| c.set(c.get() + 1));
}

fn mock_on_disable(_gc: u64, _entity: u64) {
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
) {
    if world.get_resource::<ScriptTypeMap>().is_none() {
        world.insert_resource(ScriptTypeMap::new());
    }
    world.resource_mut::<ScriptTypeMap>().register(
        script_type_id,
        name.to_owned(),
        TEST_LAYOUT_FINGERPRINT,
        mask,
    );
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
    let bits = entity_bits(entity);
    let mut slot = ScriptSlot::new(GCHandle(gc_handle), bits, mask);
    slot.started = if started { 1 } else { 0 };
    slot.enabled = if enabled { 1 } else { 0 };

    let fixed_size = world
        .resource::<ScriptTypeMap>()
        .field_blob_size(script_type_id);
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot, vec![0; fixed_size]),
            fixed_size,
        )
        .expect("script storage must be unique");
}

fn attach_indexed_script(
    world: &mut World,
    entity: Entity,
    script_type_id: ScriptTypeId,
    gc_handle: u64,
    mask: CallbackMask,
) {
    let mut slot = ScriptSlot::new(GCHandle(gc_handle), entity_bits(entity), mask);
    slot.started = 1;

    let revisions_before = world.resource::<ManagedScriptStore>().revisions();
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot, Vec::new()),
            0,
        )
        .expect("hot-attached script storage");
    index_attached_script(world, entity, script_type_id, revisions_before);
}

fn is_script_started(world: &World, entity: Entity, script_type_id: ScriptTypeId) -> bool {
    world
        .resource::<ManagedScriptStore>()
        .get(entity, script_type_id)
        .is_some_and(|entry| entry.slot().started != 0)
}

fn setup_world_with_dispatcher() -> World {
    install_counting_hooks();
    let mut world = World::new();
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(mock_dispatch_packet);
    world.insert_resource(dispatcher);
    world.insert_resource(ScriptStorageEpoch::default());
    world.insert_resource(ManagedScriptStore::new());
    world.insert_resource(ScriptTypeMap::new());
    world
}

// ---------------------------------------------------------------------------
// Dispatch behavior.
// ---------------------------------------------------------------------------

#[test]
fn dispatch_phases_noop_without_type_map_and_rebuild_when_map_appears() {
    clear_world_ptr();
    reset_counts();
    let mut world = setup_world_with_dispatcher();
    world.remove_resource::<ScriptTypeMap>();

    script_active_transitions(&mut world);
    script_update(&mut world, 0.016);
    script_fixed_update(&mut world, 0.02);
    script_late_update(&mut world, 0.016);

    assert!(batch_calls().is_empty());
    assert!(world.get_resource::<ScriptDispatchIndex>().is_none());

    let script_type = ScriptTypeId(990);
    register_script_type(
        &mut world,
        script_type,
        "LateRegistration",
        CallbackMask(CallbackMask::CB_UPDATE),
    );
    let entity = world.spawn();
    add_script(
        &mut world,
        entity,
        script_type,
        9900,
        CallbackMask(CallbackMask::CB_UPDATE),
        true,
        true,
    );
    script_update(&mut world, 0.016);

    assert_eq!(update_count(), 1);
    assert_eq!(world.resource::<ScriptDispatchIndex>().rebuild_count(), 1);
}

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
        vec![(PHASE_UPDATE, 2)],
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
            (PHASE_UPDATE, 3),
            (PHASE_FIXED_UPDATE, 3),
            (PHASE_LATE_UPDATE, 3),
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
            .phase_entries
            .is_empty(),
        "no stale batch entries may survive past the crossing"
    );

    script_fixed_update(&mut world, 0.02);
    assert!(world
        .resource::<ScriptDispatchScratch>()
        .phase_entries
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
fn despawn_after_hierarchy_deactivation_does_not_disable_twice() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    world.register_component::<acacia_ecs::Disabled>("Disabled");
    world.register_component::<acacia_ecs::DisabledByParent>("DisabledByParent");
    install_script_teardown_observer(&mut world);
    let entity = world.spawn();
    let tid = ScriptTypeId(44);
    register_script_type(&mut world, tid, "DeactivateThenDespawn", CallbackMask::ALL);
    add_script(&mut world, entity, tid, 440, CallbackMask::ALL, true, true);

    script_active_transitions(&mut world);
    world.set_active(entity, false);
    script_active_transitions(&mut world);
    assert_eq!(disable_count(), 1);
    assert!(!world
        .resource::<ManagedScriptStore>()
        .get(entity, tid)
        .unwrap()
        .is_lifecycle_active());

    assert!(world.despawn(entity));
    assert_eq!(disable_count(), 1);
    assert!(!world.resource::<ManagedScriptStore>().contains(entity, tid));
}

#[test]
fn active_transitions_steady_state_makes_no_managed_crossings() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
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
fn active_transitions_steady_state_does_not_mark_script_slots_changed() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    world.register_component::<acacia_ecs::Disabled>("Disabled");
    world.register_component::<acacia_ecs::DisabledByParent>("DisabledByParent");
    let entity = world.spawn();
    let tid = ScriptTypeId(42);
    register_script_type(&mut world, tid, "ActiveUnchanged", CallbackMask::ALL);
    add_script(&mut world, entity, tid, 420, CallbackMask::ALL, true, true);

    script_active_transitions(&mut world);
    let topology_revision = world.resource::<ManagedScriptStore>().topology_revision();
    script_active_transitions(&mut world);

    assert_eq!(
        world.resource::<ManagedScriptStore>().topology_revision(),
        topology_revision
    );
}

#[test]
fn first_dispatch_bootstraps_preexisting_slots_once() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    let entity = world.spawn();
    let tid = ScriptTypeId(43);
    register_script_type(
        &mut world,
        tid,
        "Bootstrap",
        CallbackMask(CallbackMask::CB_UPDATE),
    );
    add_script(
        &mut world,
        entity,
        tid,
        430,
        CallbackMask(CallbackMask::CB_UPDATE),
        true,
        true,
    );
    assert!(world.get_resource::<ScriptDispatchIndex>().is_none());

    script_update(&mut world, 0.016);
    script_fixed_update(&mut world, 0.016);
    script_late_update(&mut world, 0.016);

    let index = world.resource::<ScriptDispatchIndex>();
    assert_eq!(index.len(), 1);
    assert_eq!(index.rebuild_count(), 1);
    assert_eq!(index.metadata_sync_count(), 0);
    assert_eq!(update_count(), 1);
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
    world.insert_resource(ManagedScriptStore::new());
    let entity = world.spawn();
    let tid = ScriptTypeId(7);
    register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
    add_script(&mut world, entity, tid, 700, CallbackMask::ALL, true, true);

    script_late_update(&mut world, 0.016);

    assert_eq!(
        late_count(),
        0,
        "no dispatch packet callback should not increment counter"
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
fn practical_mixed_script_workloads_dispatch_deterministically_at_product_scale() {
    const TYPE_COUNT: usize = 16;
    const COMBINATIONS: [&[usize]; 8] = [
        &[0],
        &[1, 2],
        &[3, 4, 5],
        &[6],
        &[7, 8],
        &[9, 10, 11],
        &[12, 13],
        &[14, 15, 0],
    ];

    fn callback_mask(type_index: usize) -> CallbackMask {
        let bits = match type_index % 8 {
            0 => CallbackMask::CB_START | CallbackMask::CB_UPDATE,
            1 => CallbackMask::CB_FIXED,
            2 => CallbackMask::CB_LATE,
            3 => CallbackMask::CB_UPDATE | CallbackMask::CB_FIXED,
            4 => CallbackMask::CB_UPDATE | CallbackMask::CB_LATE,
            5 => CallbackMask::CB_FIXED | CallbackMask::CB_LATE,
            6 => CallbackMask::CB_ON_ENABLE | CallbackMask::CB_ON_DISABLE,
            7 => {
                CallbackMask::CB_UPDATE
                    | CallbackMask::CB_FIXED
                    | CallbackMask::CB_LATE
                    | CallbackMask::CB_ON_ENABLE
                    | CallbackMask::CB_ON_DISABLE
            }
            _ => unreachable!(),
        };
        CallbackMask(bits)
    }

    for entity_count in [64usize, 256, 1_024] {
        clear_world_ptr();
        reset_counts();

        let mut world = setup_world_with_dispatcher();
        world.register_component::<acacia_ecs::Disabled>("Disabled");
        world.register_component::<acacia_ecs::DisabledByParent>("DisabledByParent");

        let mut script_types = Vec::with_capacity(TYPE_COUNT);
        for type_index in 0..TYPE_COUNT {
            let script_type_id =
                ScriptTypeId(10_000 + u64::try_from(type_index).expect("mixed script type index"));
            register_script_type(
                &mut world,
                script_type_id,
                &format!("MixedScript{type_index}"),
                callback_mask(type_index),
            );
            script_types.push(script_type_id);
        }

        let mut next_handle = 1u64;
        let mut entity_scripts = Vec::with_capacity(entity_count);
        let mut baseline_slot_count = 0usize;
        for entity_index in 0..entity_count {
            let entity = world.spawn();
            let combination = COMBINATIONS[entity_index % COMBINATIONS.len()];
            let mut attached_types = Vec::with_capacity(combination.len());
            for &type_index in combination {
                let script_type_id = script_types[type_index];
                add_script(
                    &mut world,
                    entity,
                    script_type_id,
                    next_handle,
                    callback_mask(type_index),
                    true,
                    true,
                );
                next_handle += 1;
                attached_types.push(type_index);
                baseline_slot_count += 1;
            }
            entity_scripts.push((entity, attached_types));
        }

        script_active_transitions(&mut world);
        assert_eq!(
            world.resource::<ScriptDispatchIndex>().len(),
            baseline_slot_count
        );

        let mut inactive_entities = Vec::new();
        for (entity_index, (entity, _)) in entity_scripts.iter().enumerate() {
            if entity_index % 7 == 0 {
                world.set_active(*entity, false);
                inactive_entities.push(*entity);
            }
        }

        let expected_activity_transitions = entity_scripts
            .iter()
            .filter(|(entity, _)| !world.is_active_in_hierarchy(*entity))
            .map(|(_, types)| types.len())
            .sum::<usize>();
        script_active_transitions(&mut world);
        assert_eq!(
            disable_count(),
            u32::try_from(expected_activity_transitions).expect("mixed disable count")
        );

        let expected_phase_count = |mask_bit| {
            entity_scripts
                .iter()
                .filter(|(entity, _)| world.is_active_in_hierarchy(*entity))
                .flat_map(|(_, types)| types.iter().copied())
                .filter(|type_index| callback_mask(*type_index).has(mask_bit))
                .count()
        };
        let expected_update = expected_phase_count(CallbackMask::CB_UPDATE);
        let expected_fixed = expected_phase_count(CallbackMask::CB_FIXED);
        let expected_late = expected_phase_count(CallbackMask::CB_LATE);

        reset_counts();
        script_update(&mut world, 1.0 / 60.0);
        script_fixed_update(&mut world, 1.0 / 60.0);
        script_late_update(&mut world, 1.0 / 60.0);
        assert_eq!(
            update_count(),
            u32::try_from(expected_update).expect("mixed update count")
        );
        assert_eq!(
            fixed_count(),
            u32::try_from(expected_fixed).expect("mixed fixed count")
        );
        assert_eq!(
            late_count(),
            u32::try_from(expected_late).expect("mixed late count")
        );

        let wave_type_index = 15usize;
        let wave_type = script_types[wave_type_index];
        let wave_size = (entity_count / 2).min(64);
        let wave_entities = entity_scripts
            .iter()
            .map(|(entity, _)| *entity)
            .filter(|entity| world.is_active_in_hierarchy(*entity))
            .filter(|entity| {
                !world
                    .resource::<ManagedScriptStore>()
                    .contains(*entity, wave_type)
            })
            .take(wave_size)
            .collect::<Vec<_>>();
        assert_eq!(wave_entities.len(), wave_size);
        for entity in &wave_entities {
            attach_indexed_script(
                &mut world,
                *entity,
                wave_type,
                next_handle,
                callback_mask(wave_type_index),
            );
            next_handle += 1;
        }
        assert_eq!(
            world.resource::<ScriptDispatchIndex>().len(),
            baseline_slot_count + wave_size
        );

        reset_counts();
        script_update(&mut world, 1.0 / 60.0);
        script_fixed_update(&mut world, 1.0 / 60.0);
        script_late_update(&mut world, 1.0 / 60.0);
        assert_eq!(update_count() as usize, expected_update + wave_size);
        assert_eq!(fixed_count() as usize, expected_fixed + wave_size);
        assert_eq!(late_count() as usize, expected_late + wave_size);

        for entity in &wave_entities {
            let revisions_before = world.resource::<ManagedScriptStore>().revisions();
            assert!(world
                .resource_mut::<ManagedScriptStore>()
                .remove(*entity, wave_type)
                .is_some());
            remove_indexed_script(&mut world, *entity, wave_type, revisions_before);
        }
        assert_eq!(
            world.resource::<ScriptDispatchIndex>().len(),
            baseline_slot_count
        );

        reset_counts();
        script_update(&mut world, 1.0 / 60.0);
        script_fixed_update(&mut world, 1.0 / 60.0);
        script_late_update(&mut world, 1.0 / 60.0);
        assert_eq!(update_count() as usize, expected_update);
        assert_eq!(fixed_count() as usize, expected_fixed);
        assert_eq!(late_count() as usize, expected_late);

        reset_counts();
        for entity in &inactive_entities {
            world.set_active(*entity, true);
        }
        script_active_transitions(&mut world);
        assert_eq!(enable_count() as usize, expected_activity_transitions);
    }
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
// ---------------------------------------------------------------------------
// Authoritative fixed-blob storage remains native during dispatch.
// ---------------------------------------------------------------------------

fn register_field_blob(
    world: &mut World,
    script_type_id: ScriptTypeId,
    user_field_size: usize,
) -> usize {
    fn align_up(value: usize, align: usize) -> usize {
        debug_assert!(align.is_power_of_two());
        (value + align - 1) & !(align - 1)
    }

    let align = if user_field_size >= 8 {
        8
    } else if user_field_size >= 4 {
        4
    } else {
        1
    };
    let blob_size = align_up(user_field_size, align);
    world.resource_mut::<ScriptTypeMap>().register_field_blob(
        script_type_id,
        blob_size,
        align,
        user_field_size,
    );
    blob_size
}

#[test]
fn fixed_blob_storage_is_not_part_of_batch_dispatch() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    let tid = ScriptTypeId(300);
    register_script_type(&mut world, tid, "NativeBlob", CallbackMask::ALL);
    let blob_size = register_field_blob(&mut world, tid, 8);
    let entity = world.spawn();
    add_script(&mut world, entity, tid, 3000, CallbackMask::ALL, true, true);

    world
        .resource_mut::<ManagedScriptStore>()
        .fixed_fields_mut(entity, tid)
        .unwrap()
        .fill(0xA5);

    script_update(&mut world, 0.016);

    assert_eq!(update_count(), 1);
    assert_eq!(batch_calls(), vec![(PHASE_UPDATE, 1)]);
    let bytes = world
        .resource::<ManagedScriptStore>()
        .get(entity, tid)
        .unwrap()
        .fixed_fields();
    assert_eq!(bytes.len(), blob_size);
    assert!(bytes.iter().all(|byte| *byte == 0xA5));
}

// ---------------------------------------------------------------------------
// Callbacks re-entering the World through the FFI.
// ---------------------------------------------------------------------------

thread_local! {
    static WORLD_MUT_COUNT: Cell<u32> = const { Cell::new(0) };
    static UPDATE_ACTIVE_COMMAND: Cell<Option<(u64, bool)>> = const { Cell::new(None) };
}

fn hook_update_with_world_mut(_gc: u64, _entity: u64, _dt: f32) {
    let result = world_ptr::with_world_mut(|world| {
        let _ = world.alive_count();
    });
    if result.is_some() {
        WORLD_MUT_COUNT.with(|c| c.set(c.get() + 1));
    }
}

fn hook_update_sets_target_active(_gc: u64, _entity: u64, _dt: f32) {
    let Some((bits, active)) = UPDATE_ACTIVE_COMMAND.with(Cell::get) else {
        return;
    };
    script_commands::push_command(script_commands::CoreCommand::SetActive {
        entity: Entity::new(bits as u32, (bits >> 32) as u32),
        active,
    });
}

fn phase_activity_world(target_initially_active: bool) -> (World, Entity) {
    reset_counts();
    let mut world = setup_world_with_dispatcher();
    world.register_component::<acacia_ecs::Disabled>("Disabled");
    world.register_component::<acacia_ecs::DisabledByParent>("DisabledByParent");
    let update_type = ScriptTypeId(575);
    let late_type = ScriptTypeId(576);
    register_script_type(
        &mut world,
        update_type,
        "ActivityController",
        CallbackMask(CallbackMask::CB_UPDATE),
    );
    register_script_type(
        &mut world,
        late_type,
        "ActivityTarget",
        CallbackMask(
            CallbackMask::CB_LATE | CallbackMask::CB_ON_ENABLE | CallbackMask::CB_ON_DISABLE,
        ),
    );
    let controller = world.spawn();
    let target = world.spawn();
    world.set_active(target, target_initially_active);
    add_script(
        &mut world,
        controller,
        update_type,
        5750,
        CallbackMask(CallbackMask::CB_UPDATE),
        true,
        true,
    );
    add_script(
        &mut world,
        target,
        late_type,
        5760,
        CallbackMask(
            CallbackMask::CB_LATE | CallbackMask::CB_ON_ENABLE | CallbackMask::CB_ON_DISABLE,
        ),
        true,
        true,
    );
    HOOK_UPDATE.with(|hook| hook.set(Some(hook_update_sets_target_active)));
    (world, target)
}

#[test]
fn update_command_deactivation_skips_late_update_and_preserves_disable_transition() {
    let (mut world, target) = phase_activity_world(true);
    UPDATE_ACTIVE_COMMAND.with(|command| command.set(Some((entity_bits(target), false))));

    script_update(&mut world, 0.016);
    assert!(!world.is_active_in_hierarchy(target));
    script_late_update(&mut world, 0.016);
    assert_eq!(late_count(), 0);
    script_active_transitions(&mut world);
    assert_eq!(disable_count(), 1);
    UPDATE_ACTIVE_COMMAND.with(|command| command.set(None));
}

#[test]
fn update_command_activation_enables_late_update_and_preserves_enable_transition() {
    let (mut world, target) = phase_activity_world(false);
    UPDATE_ACTIVE_COMMAND.with(|command| command.set(Some((entity_bits(target), true))));

    script_update(&mut world, 0.016);
    assert!(world.is_active_in_hierarchy(target));
    script_late_update(&mut world, 0.016);
    assert_eq!(late_count(), 1);
    script_active_transitions(&mut world);
    assert_eq!(enable_count(), 1);
    UPDATE_ACTIVE_COMMAND.with(|command| command.set(None));
}

#[test]
fn managed_script_removal_prunes_live_entity_from_dispatch_index() {
    reset_counts();
    let mut world = setup_world_with_dispatcher();
    let script_type = ScriptTypeId(577);
    register_script_type(
        &mut world,
        script_type,
        "RawRemoval",
        CallbackMask(CallbackMask::CB_UPDATE | CallbackMask::CB_LATE),
    );
    let entity = world.spawn();
    add_script(
        &mut world,
        entity,
        script_type,
        5770,
        CallbackMask(CallbackMask::CB_UPDATE | CallbackMask::CB_LATE),
        true,
        true,
    );
    script_update(&mut world, 0.016);
    assert_eq!(update_count(), 1);
    assert_eq!(world.resource::<ScriptDispatchIndex>().len(), 1);

    let revisions_before = world.resource::<ManagedScriptStore>().revisions();
    assert!(world
        .resource_mut::<ManagedScriptStore>()
        .remove(entity, script_type)
        .is_some());
    remove_indexed_script(&mut world, entity, script_type, revisions_before);
    reset_counts();
    script_late_update(&mut world, 0.016);

    assert_eq!(late_count(), 0);
    assert!(world.resource::<ScriptDispatchIndex>().is_empty());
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
        .phase_entries
        .capacity();
    assert!(capacity >= 8);
    assert_eq!(fixed_count(), 8);

    script_fixed_update(&mut world, 0.02);
    assert_eq!(
        world
            .resource::<ScriptDispatchScratch>()
            .phase_entries
            .capacity(),
        capacity
    );
    assert_eq!(fixed_count(), 16);

    script_late_update(&mut world, 0.016);
    assert_eq!(
        world
            .resource::<ScriptDispatchScratch>()
            .phase_entries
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

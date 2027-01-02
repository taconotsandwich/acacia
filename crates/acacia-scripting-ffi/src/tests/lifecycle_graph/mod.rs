mod clock;

use acacia_core::engine::EntityBits;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use acacia_app::App;
use acacia_ecs::Phase;
use acacia_script_time::schedule_sets::{
    NATIVE_SCRIPTS_DECLARED_LATE_SET, NATIVE_SCRIPTS_DECLARED_UPDATE_SET, NATIVE_SCRIPTS_LATE_UPDATE_SET,
    NATIVE_SCRIPTS_UPDATE_SET,
};
use acacia_scripting_core::ffi::world_ptr;
use acacia_scripting_core::managed_lifecycle::{
    MANAGED_SCRIPT_STATE_DOMAIN, ManagedLifecycleDescriptor, ManagedLifecycleRegistry,
};
use acacia_scripting_core::script_packet::{
    DispatchPhaseEntry, DispatchPhaseRecord, Opcode, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES,
    PHASE_ENTRY_FLAG_INVOKE, PHASE_ENTRY_FLAG_START, PacketHeader, PacketStatus, PacketView, ScriptDispatchPhase,
    ScriptStorageEpoch,
};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::{ManagedScriptEntry, ManagedScriptStore, ScriptDispatcher, ScriptTypeMap};
use {
    acacia_script_fields::reference_table::GCHandle,
    acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId},
};

use super::event_test_support::{hold_bits, hold_until_overlap, holds};
use super::*;

static TEST_LOCK: Mutex<()> = Mutex::new(());
static CALLS: Mutex<Vec<(u64, u32, bool)>> = Mutex::new(Vec::new());
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
static MAX_ACTIVE: AtomicUsize = AtomicUsize::new(0);
/// The script types whose callbacks wait for a second running callback; see [`holds`].
static HOLD_TYPES: AtomicU64 = AtomicU64::new(0);

/// Execution-order log: one marker per managed dispatch and per native probe,
/// appended as each runs, so a single run of the schedule yields the observed
/// cross-language order.
static ORDER: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

const MANAGED_UPDATE: &str = "managed::update";
const MANAGED_FIXED: &str = "managed::fixed";
const MANAGED_LATE: &str = "managed::late";
const NATIVE_UPDATE: &str = "native::update";
const NATIVE_LATE: &str = "native::late";
const NATIVE_DECLARED_UPDATE: &str = "native::declared::update";
const NATIVE_DECLARED_LATE: &str = "native::declared::late";

unsafe extern "C" fn capture_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: the lifecycle graph tests install this mock only as
    // `ScriptDispatcher::dispatch_packet`; the graph's `ManagedPhasePacket` and the control
    // crossings call it with the non-null pointer and exact length of their own mutably borrowed
    // packet Vec, so the bytes are initialized, writable, and exclusive to this callback; u8 needs
    // no alignment.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request_header = match PacketView::decode_request(packet) {
        Ok(request) => request.header(),
        Err(_) => return u32::from(PacketStatus::InvalidPacket),
    };
    if request_header.opcode == Opcode::DispatchPhase {
        let (dispatch_phase, entries) = {
            let request = match PacketView::decode_request(packet) {
                Ok(request) => request,
                Err(_) => return u32::from(PacketStatus::InvalidPacket),
            };
            let phase = match request.records::<DispatchPhaseRecord>(
                request.header().records_offset,
                request.header().record_count,
                "phase",
            ) {
                Ok(records) if records.len() == 1 => records[0],
                _ => return u32::from(PacketStatus::InvalidPacket),
            };
            let entries =
                match request.records::<DispatchPhaseEntry>(phase.entries_offset, phase.entry_count, "entries") {
                    Ok(entries) => entries,
                    Err(_) => return u32::from(PacketStatus::InvalidPacket),
                };
            (phase.phase, entries)
        };
        let world_available = world_ptr::with_world(|_| ()).is_some();
        let active = ACTIVE.fetch_add(1, Ordering::AcqRel) + 1;
        MAX_ACTIVE.fetch_max(active, Ordering::AcqRel);
        if !world_available && holds(&HOLD_TYPES, entries.iter().map(|entry| entry.script_type_id)) {
            hold_until_overlap(&MAX_ACTIVE);
        }
        std::thread::sleep(Duration::from_millis(2));
        {
            let mut calls = CALLS.lock().unwrap_or_else(|error| error.into_inner());
            for entry in entries {
                calls.push((entry.script_type_id, entry.flags, world_available));
                clock::capture(entry.script_type_id, dispatch_phase);
            }
        }
        record_order(managed_label(dispatch_phase));
        ACTIVE.fetch_sub(1, Ordering::AcqRel);
    }
    packet.fill(0);
    PacketHeader {
        opcode: request_header.opcode,
        flags: PACKET_FLAG_RESPONSE,
        status: PacketStatus::Ok,
        used_bytes: PACKET_HEADER_BYTES as u32,
        required_bytes: PACKET_HEADER_BYTES as u32,
        record_count: 0,
        records_offset: 0,
        payload_offset: 0,
        payload_length: 0,
        request_id: request_header.request_id,
        transaction_id: 0,
        storage_epoch: request_header.storage_epoch,
    }
    .encode(packet)
    .unwrap();
    u32::from(PacketStatus::Ok)
}

fn reset_capture() {
    clock::reset();
    CALLS.lock().unwrap_or_else(|error| error.into_inner()).clear();
    ORDER.lock().unwrap_or_else(|error| error.into_inner()).clear();
    ACTIVE.store(0, Ordering::Release);
    MAX_ACTIVE.store(0, Ordering::Release);
    HOLD_TYPES.store(0, Ordering::Release);
}

/// The marker a managed dispatch of `phase` leaves in [`ORDER`].
fn managed_label(phase: ScriptDispatchPhase) -> &'static str {
    match phase {
        ScriptDispatchPhase::Update => MANAGED_UPDATE,
        ScriptDispatchPhase::FixedUpdate => MANAGED_FIXED,
        ScriptDispatchPhase::LateUpdate => MANAGED_LATE,
    }
}

fn record_order(label: &'static str) {
    ORDER.lock().unwrap_or_else(|error| error.into_inner()).push(label);
}

fn order_log() -> Vec<&'static str> {
    ORDER.lock().unwrap_or_else(|error| error.into_inner()).clone()
}

fn register_type(app: &mut App, type_id: ScriptTypeId, mask: CallbackMask, declared: bool) {
    if app.world.get_resource::<ScriptTypeMap>().is_none() {
        app.world.insert_resource(ScriptTypeMap::new());
    }
    app.world.resource_mut::<ScriptTypeMap>().register(
        type_id,
        format!("Game.Script{}", type_id.value()),
        0x97d6_34c2_e8ab_1000 | type_id.value(),
        mask,
    );
    if declared {
        let key = acacia_ecs::LogicalAccessKey::new(MANAGED_SCRIPT_STATE_DOMAIN, type_id.value());
        for callback_bit in [
            CallbackMask::CB_START,
            CallbackMask::CB_UPDATE,
            CallbackMask::CB_FIXED,
            CallbackMask::CB_LATE,
        ] {
            if mask.has(callback_bit) {
                app.world
                    .resource_mut::<ManagedLifecycleRegistry>()
                    .register(
                        type_id,
                        callback_bit,
                        ManagedLifecycleDescriptor::declared(Vec::new(), vec![key]).unwrap(),
                    )
                    .unwrap();
            }
        }
    }
}

fn attach(app: &mut App, type_id: ScriptTypeId, handle: u64) {
    let entity = app.world.spawn();
    let bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    let mask = app.world.resource::<ScriptTypeMap>().callback_mask(type_id).unwrap();
    app.world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            type_id,
            ManagedScriptEntry::new(ScriptSlot::new(GCHandle(handle), bits, mask), Vec::new()),
            0,
        )
        .unwrap();
    acacia_scripting_core::managed_component::attach(&mut app.world, entity, type_id, true);
}

/// Install one probe per native script set of the update and late-update phases,
/// mirroring both native arms: a world-exclusive probe for the stage runner's set
/// and a declared-access one for the parallel nodes' set. No probe carries a
/// schedule node key, so a reconcile never removes one - only its insertion order
/// relative to the managed nodes shifts.
fn install_native_probes(app: &mut App) {
    app.schedule
        .add_exclusive_system_to_set(Phase::Update, NATIVE_SCRIPTS_UPDATE_SET, |_| {
            record_order(NATIVE_UPDATE);
        });
    app.schedule
        .add_system_to_set(Phase::Update, NATIVE_SCRIPTS_DECLARED_UPDATE_SET, || {
            record_order(NATIVE_DECLARED_UPDATE);
        });
    app.schedule
        .add_exclusive_system_to_set(Phase::LateUpdate, NATIVE_SCRIPTS_LATE_UPDATE_SET, |_| {
            record_order(NATIVE_LATE);
        });
    app.schedule
        .add_system_to_set(Phase::LateUpdate, NATIVE_SCRIPTS_DECLARED_LATE_SET, || {
            record_order(NATIVE_DECLARED_LATE);
        });
}

/// Assert the observed run put every managed dispatch of one phase ahead of that
/// phase's native probes.
fn assert_managed_precedes_native(log: &[&str], managed: &str, natives: [&str; 2]) {
    let last_managed = log
        .iter()
        .rposition(|entry| *entry == managed)
        .unwrap_or_else(|| panic!("no {managed} dispatch in {log:?}"));
    for native in natives {
        let first_native = log
            .iter()
            .position(|entry| *entry == native)
            .unwrap_or_else(|| panic!("no {native} probe in {log:?}"));
        assert!(
            last_managed < first_native,
            "{managed} must run before {native}: {log:?}"
        );
    }
}

fn app_with_dispatcher() -> App {
    let mut app = App::new();
    app.add_plugin(crate::ScriptingPlugin);
    app.world.resource_mut::<ScriptDispatcher>().dispatch_packet = Some(capture_dispatch);
    assert!(app.world.resource::<ScriptStorageEpoch>().get() != 0);
    app
}

#[test]
fn start_wave_precedes_update_and_declared_nodes_overlap() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_capture();
    let mut app = app_with_dispatcher();
    let mask = CallbackMask(CallbackMask::CB_START | CallbackMask::CB_UPDATE);
    register_type(&mut app, ScriptTypeId::from_raw_unchecked(1), mask, true);
    register_type(&mut app, ScriptTypeId::from_raw_unchecked(2), mask, true);
    register_type(&mut app, ScriptTypeId::from_raw_unchecked(3), mask, false);
    HOLD_TYPES.store(hold_bits([1, 2]), Ordering::Release);
    attach(&mut app, ScriptTypeId::from_raw_unchecked(1), 11);
    attach(&mut app, ScriptTypeId::from_raw_unchecked(2), 22);
    attach(&mut app, ScriptTypeId::from_raw_unchecked(3), 33);
    reconcile_managed_lifecycle_graph(&mut app);

    rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .unwrap()
        .install(|| app.update());

    let calls = CALLS.lock().unwrap_or_else(|error| error.into_inner()).clone();
    let first_update = calls
        .iter()
        .position(|(_, flags, _)| flags & PHASE_ENTRY_FLAG_INVOKE != 0)
        .unwrap();
    assert!(
        calls[..first_update]
            .iter()
            .all(|(_, flags, _)| flags & PHASE_ENTRY_FLAG_START != 0)
    );
    assert_eq!(
        calls
            .iter()
            .filter(|(_, flags, _)| flags & PHASE_ENTRY_FLAG_START != 0)
            .count(),
        3
    );
    assert!(
        calls
            .iter()
            .filter(|(type_id, _, _)| *type_id <= 2)
            .all(|(_, _, world_available)| !world_available)
    );
    assert!(
        calls
            .iter()
            .filter(|(type_id, _, _)| *type_id == 3)
            .all(|(_, _, world_available)| *world_available)
    );
    assert!(MAX_ACTIVE.load(Ordering::Acquire) >= 2);
    assert!(
        app.world
            .resource::<ManagedScriptStore>()
            .iter()
            .all(|(_, _, entry)| entry.slot().is_started())
    );
}

#[test]
fn managed_scripts_run_before_native_scripts_in_either_installation_order() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_capture();
    let mut app = app_with_dispatcher();
    let mask = CallbackMask(CallbackMask::CB_UPDATE | CallbackMask::CB_LATE);
    register_type(&mut app, ScriptTypeId::from_raw_unchecked(1), mask, true);
    register_type(&mut app, ScriptTypeId::from_raw_unchecked(2), mask, false);
    attach(&mut app, ScriptTypeId::from_raw_unchecked(1), 11);
    attach(&mut app, ScriptTypeId::from_raw_unchecked(2), 22);
    // Natives installed first, so the managed nodes take the later insertion order.
    install_native_probes(&mut app);
    reconcile_managed_lifecycle_graph(&mut app);

    let pool = rayon::ThreadPoolBuilder::new().num_threads(4).build().unwrap();
    pool.install(|| app.update());

    let first = order_log();
    assert_managed_precedes_native(&first, MANAGED_UPDATE, [NATIVE_UPDATE, NATIVE_DECLARED_UPDATE]);
    assert_managed_precedes_native(&first, MANAGED_LATE, [NATIVE_LATE, NATIVE_DECLARED_LATE]);

    // Reconciling again removes and re-upserts every managed node, so the managed
    // insertion order now trails the natives' - the arrangement a hot reload or a
    // type-map revision bump produces.
    reset_capture();
    reconcile_managed_lifecycle_graph(&mut app);
    pool.install(|| app.update());

    let second = order_log();
    assert_managed_precedes_native(&second, MANAGED_UPDATE, [NATIVE_UPDATE, NATIVE_DECLARED_UPDATE]);
    assert_managed_precedes_native(&second, MANAGED_LATE, [NATIVE_LATE, NATIVE_DECLARED_LATE]);
}

/// Runs managed scripts of both access modes and checks, after each of several reconciles, that
/// every managed callback of a stage runs before the probe paired with it. The probes are already
/// in `app`, so only the graph's edges can put them after the managed nodes.
fn assert_probes_follow_managed(mut app: App, probes: &[(&str, &str)]) {
    let mask = CallbackMask(CallbackMask::CB_UPDATE | CallbackMask::CB_FIXED | CallbackMask::CB_LATE);
    register_type(&mut app, ScriptTypeId::from_raw_unchecked(1), mask, true);
    register_type(&mut app, ScriptTypeId::from_raw_unchecked(2), mask, false);
    attach(&mut app, ScriptTypeId::from_raw_unchecked(1), 11);
    attach(&mut app, ScriptTypeId::from_raw_unchecked(2), 22);
    for _ in 0..3 {
        reset_capture();
        reconcile_managed_lifecycle_graph(&mut app);
        // Start runs in Update, so warm one frame before testing FixedUpdate.
        app.update();
        reset_capture();
        app.update();
        let log = order_log();
        for (managed, probe) in probes {
            let last_managed = log.iter().rposition(|entry| entry == managed).unwrap();
            let probe = log.iter().position(|entry| entry == probe).unwrap();
            assert!(last_managed < probe, "{log:?}");
        }
    }
}

#[test]
fn animation_runs_after_managed_callbacks_across_reconciliation() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let mut app = app_with_dispatcher();
    app.schedule
        .add_system_to_set(Phase::FixedUpdate, "AnimEvaluate", || record_order("animation::fixed"));
    app.schedule
        .add_system_to_set(Phase::LateUpdate, "AnimEvaluate", || record_order("animation::late"));
    assert_probes_follow_managed(
        app,
        &[(MANAGED_FIXED, "animation::fixed"), (MANAGED_LATE, "animation::late")],
    );
}

#[test]
fn validation_and_replication_run_after_managed_callbacks_across_reconciliation() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let mut app = app_with_dispatcher();
    app.schedule
        .add_system_to_set(Phase::LateUpdate, "net_validate", || record_order("net::validate"));
    app.schedule
        .add_system_to_set(Phase::LateUpdate, "net_replication_emit", || record_order("net::emit"));
    assert_probes_follow_managed(app, &[(MANAGED_LATE, "net::validate"), (MANAGED_LATE, "net::emit")]);
}

#[test]
fn declared_graph_sustains_many_type_batches_without_world_access() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_capture();
    let mut app = app_with_dispatcher();
    let mask = CallbackMask(CallbackMask::CB_UPDATE);
    for type_value in 1..=64 {
        let type_id = ScriptTypeId::from_raw_unchecked(type_value);
        register_type(&mut app, type_id, mask, true);
        for instance in 0..16 {
            attach(&mut app, type_id, type_value * 100 + instance + 1);
        }
    }
    reconcile_managed_lifecycle_graph(&mut app);
    HOLD_TYPES.store(hold_bits([1, 2]), Ordering::Release);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(4).build().unwrap();
    pool.install(|| {
        for _ in 0..12 {
            app.update();
        }
    });

    let calls = CALLS.lock().unwrap_or_else(|error| error.into_inner());
    assert_eq!(calls.len(), 64 * 16 * 12);
    assert!(calls.iter().all(|(_, _, world_available)| !world_available));
    assert!(MAX_ACTIVE.load(Ordering::Acquire) >= 2);
}

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use acacia_app::{App, MinimalPlugins, TagSettings, Time};
use acacia_binary::binary_value::encode_table;
use acacia_binary::{Table, Value};
use acacia_ecs::TagRegistry;
use acacia_node::NodePlugin;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::{entity, read_world, write_world};
use acacia_scripting_core::ffi::world_ptr;
use acacia_scripting_core::managed_lifecycle::MANAGED_SCRIPT_STATE_DOMAIN;
use acacia_scripting_core::script_packet::PHASE_ENTRY_FLAG_START;

use super::support::*;
use crate::ffi::node::acacia_node_create_with_dimension;

/// The harness tests share [`CALLS`] and [`FAIL_PHASES`], which the
/// dispatcher reaches from worker threads as well as the test's own.
static TEST_LOCK: Mutex<()> = Mutex::new(());
static CALLS: Mutex<Vec<Call>> = Mutex::new(Vec::new());
static FAIL_PHASES: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Phase {
        phase: ScriptDispatchPhase,
        gc_handle: u64,
        flags: u32,
        world_access: bool,
    },
    Control {
        control: ScriptDispatchControl,
        gc_handle: u64,
    },
}

const START: u32 = PHASE_ENTRY_FLAG_START;
const INVOKE: u32 = PHASE_ENTRY_FLAG_INVOKE;
const ACCESS_EXCLUSIVE: u8 = 0;
const ACCESS_DECLARED: u8 = 1;

/// Records every phase entry and lifecycle control it receives, and answers
/// `Ok`, or `InvalidPacket` for a phase while [`FAIL_PHASES`] is set.
unsafe extern "C" fn record_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: the harness tests install this as the harness's dispatch entry, which every native
    // crossing calls with the pointer and exact length of its own mutably borrowed packet Vec, so
    // the bytes are initialized, writable and exclusive to this call; u8 needs no alignment.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let Ok(view) = PacketView::decode_request(packet) else {
        return u32::from(PacketStatus::InvalidPacket);
    };
    let request = view.header();
    let recorded = match request.opcode {
        Opcode::DispatchPhase => record_phase(&view),
        Opcode::DispatchControl => record_controls(&view),
        _ => Ok(true),
    };
    let status = match recorded {
        Ok(true) => PacketStatus::Ok,
        Ok(false) | Err(_) => PacketStatus::InvalidPacket,
    };
    packet.fill(0);
    PacketHeader {
        opcode: request.opcode,
        flags: PACKET_FLAG_RESPONSE,
        status,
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
    .expect("a response header fits the request packet");
    u32::from(status)
}

fn record_phase(view: &PacketView<'_>) -> WireResult<bool> {
    let header = view.header();
    let phase = view.records::<DispatchPhaseRecord>(header.records_offset, 1, "harness phase")?[0];
    let entries = view.records::<DispatchPhaseEntry>(phase.entries_offset, phase.entry_count, "harness entries")?;
    let world_access = world_ptr::with_world(|_| ()).is_some();
    let mut calls = CALLS.lock().unwrap_or_else(|error| error.into_inner());
    for entry in entries {
        calls.push(Call::Phase {
            phase: phase.phase,
            gc_handle: entry.gc_handle,
            flags: entry.flags,
            world_access,
        });
    }
    Ok(!FAIL_PHASES.load(Ordering::Acquire))
}

fn record_controls(view: &PacketView<'_>) -> WireResult<bool> {
    let header = view.header();
    let controls = view.records::<DispatchControlRecord>(header.records_offset, header.record_count, "controls")?;
    let mut calls = CALLS.lock().unwrap_or_else(|error| error.into_inner());
    for control in controls {
        let lifecycle = matches!(
            control.control,
            ScriptDispatchControl::Awake
                | ScriptDispatchControl::Enable
                | ScriptDispatchControl::Disable
                | ScriptDispatchControl::Destroy
                | ScriptDispatchControl::ApplicationQuit
                | ScriptDispatchControl::ApplicationFocusGained
                | ScriptDispatchControl::ApplicationFocusLost
                | ScriptDispatchControl::ApplicationSuspended
                | ScriptDispatchControl::ApplicationResumed
                | ScriptDispatchControl::LowMemory
        );
        if !lifecycle {
            continue;
        }
        let entries =
            view.records::<DispatchLifecycleEntry>(control.entries_offset, control.entry_count, "lifecycle entries")?;
        for entry in entries {
            calls.push(Call::Control {
                control: control.control,
                gc_handle: entry.gc_handle,
            });
        }
    }
    Ok(true)
}

/// The world these tests step: nodes and the scripting plugin, no package.
fn harness_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(NodePlugin);
    app.add_plugin(crate::ScriptingPlugin);
    app
}

/// Holds the shared capture for one test and installs a harness for it,
/// uninstalling the harness when the test ends if the test has not.
struct Harness {
    handle: u64,
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl Harness {
    fn install() -> Self {
        let lock = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
        CALLS.lock().unwrap_or_else(|error| error.into_inner()).clear();
        FAIL_PHASES.store(false, Ordering::Release);
        // SAFETY: `record_dispatch` is a plain function, callable for the whole test and never
        // unwinding: every failure it meets becomes a packet status.
        let handle = unsafe { install_script_harness(harness_app(), Some(record_dispatch)) };
        assert_ne!(handle, 0, "{}", peek_last_error());
        Self { handle, _lock: lock }
    }

    fn update(&self) {
        assert_eq!(
            acacia_script_harness_update(self.handle),
            StatusCode::Ok,
            "{}",
            peek_last_error()
        );
    }

    fn fixed_update(&self) {
        assert_eq!(
            acacia_script_harness_fixed_update(self.handle),
            StatusCode::Ok,
            "{}",
            peek_last_error()
        );
    }

    fn late_update(&self) {
        assert_eq!(
            acacia_script_harness_late_update(self.handle),
            StatusCode::Ok,
            "{}",
            peek_last_error()
        );
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        acacia_script_harness_uninstall(self.handle);
    }
}

fn take_calls() -> Vec<Call> {
    std::mem::take(&mut *CALLS.lock().unwrap_or_else(|error| error.into_inner()))
}

fn phase_calls(calls: &[Call]) -> Vec<(ScriptDispatchPhase, u64, u32)> {
    calls
        .iter()
        .filter_map(|call| match *call {
            Call::Phase {
                phase,
                gc_handle,
                flags,
                ..
            } => Some((phase, gc_handle, flags & (START | INVOKE))),
            Call::Control { .. } => None,
        })
        .collect()
}

fn control_calls(calls: &[Call]) -> Vec<(ScriptDispatchControl, u64)> {
    calls
        .iter()
        .filter_map(|call| match *call {
            Call::Control { control, gc_handle } => Some((control, gc_handle)),
            Call::Phase { .. } => None,
        })
        .collect()
}

fn script_type(value: u64) -> FfiScriptTypeId {
    FfiScriptTypeId(0x4a11_0000_0000_0000 | value)
}

/// Register a fieldless script type with `mask` in the harness world, its
/// frame callbacks declared over the script's own state when `declared`.
fn register(type_id: FfiScriptTypeId, mask: u32, declared: bool) {
    let name = format!("Harness.Script{:x}", type_id.0);
    // SAFETY: `name` is a live `String` for the whole call, so `name_ptr` points to `name_len`
    // valid UTF-8 bytes as `acacia_script_register_type` requires; the length fits in i32.
    let status = unsafe {
        acacia_script_register_type(type_id, TEST_LAYOUT_FINGERPRINT, name.as_ptr(), name.len() as i32, mask)
    };
    assert_eq!(status, StatusCode::Ok, "{}", peek_last_error());
    let frame_bits = [
        CallbackMask::CB_START,
        CallbackMask::CB_UPDATE,
        CallbackMask::CB_FIXED,
        CallbackMask::CB_LATE,
    ];
    for bit in frame_bits.into_iter().filter(|bit| mask & bit != 0) {
        let key = [MANAGED_SCRIPT_STATE_DOMAIN, type_id.0];
        let (mode, keys, count) = if declared {
            (ACCESS_DECLARED, key.as_ptr(), 1)
        } else {
            (ACCESS_EXCLUSIVE, std::ptr::null(), 0)
        };
        // SAFETY: `keys` is null with a zero count, or points to `key`, the two u64 halves of one
        // logical key, live for the call; the read list is null with a zero count.
        let status =
            unsafe { acacia_script_set_lifecycle_descriptor(type_id, bit, mode, std::ptr::null(), 0, keys, count) };
        assert_eq!(status, StatusCode::Ok, "{}", peek_last_error());
    }
}

/// A new node with a script of `type_id` backed by `gc_handle`.
fn attach(type_id: FfiScriptTypeId, gc_handle: u64) -> FfiEntity {
    let node = acacia_node_create_with_dimension(0);
    assert_ne!(node.0, 0, "{}", peek_last_error());
    let status = acacia_script_attach(node, type_id, FfiGCHandle(gc_handle));
    assert_eq!(status, StatusCode::Ok, "{}", peek_last_error());
    node
}

fn time() -> (u64, f64, f64, u64, f64) {
    read_world(|world| {
        let time = world.resource::<Time>();
        (
            time.frame_count(),
            time.elapsed_time(),
            time.unscaled_elapsed_time(),
            time.fixed_tick_count(),
            time.fixed_elapsed_time(),
        )
    })
    .expect("the harness world is bound between calls")
}

#[test]
fn install_refuses_a_missing_dispatcher_and_a_second_harness() {
    let harness = Harness::install();

    // SAFETY: a null dispatch entry is refused before anything calls it.
    assert_eq!(unsafe { install_script_harness(harness_app(), None) }, 0);
    assert!(peek_last_error().contains("managed dispatch entry"));
    assert_eq!(
        // SAFETY: as in `Harness::install`.
        unsafe { install_script_harness(harness_app(), Some(record_dispatch)) },
        0
    );
    assert!(peek_last_error().contains("already installed"));
    assert_eq!(
        acacia_script_harness_uninstall(harness.handle + 1),
        StatusCode::InvalidHandle
    );
    assert_eq!(
        acacia_script_harness_update(harness.handle + 1),
        StatusCode::InvalidHandle
    );
}

#[test]
fn uninstall_unbinds_the_world_and_frees_the_handle() {
    let harness = Harness::install();
    assert_eq!(acacia_script_harness_uninstall(harness.handle), StatusCode::Ok);

    assert!(read_world(|_| ()).is_none());
    assert_eq!(acacia_script_harness_update(harness.handle), StatusCode::InvalidHandle);
    assert_eq!(
        acacia_script_harness_uninstall(harness.handle),
        StatusCode::InvalidHandle
    );
    // SAFETY: as in `Harness::install`.
    let again = unsafe { install_script_harness(harness_app(), Some(record_dispatch)) };
    assert_ne!(again, 0, "{}", peek_last_error());
    assert_eq!(acacia_script_harness_uninstall(again), StatusCode::Ok);
}

#[test]
fn attach_runs_awake_then_on_enable() {
    let _harness = Harness::install();
    let script = script_type(1);
    register(script, CallbackMask::CB_AWAKE | CallbackMask::CB_ON_ENABLE, false);

    attach(script, 11);

    assert_eq!(
        control_calls(&take_calls()),
        [(ScriptDispatchControl::Awake, 11), (ScriptDispatchControl::Enable, 11)]
    );
}

#[test]
fn update_starts_every_script_before_any_update_and_starts_each_once() {
    let harness = Harness::install();
    let script = script_type(2);
    register(script, CallbackMask::CB_START | CallbackMask::CB_UPDATE, false);
    attach(script, 21);
    attach(script, 22);
    take_calls();

    harness.update();
    let first = phase_calls(&take_calls());
    harness.update();
    let second = phase_calls(&take_calls());

    let update = ScriptDispatchPhase::Update;
    assert_eq!(
        first,
        [
            (update, 21, START),
            (update, 22, START),
            (update, 21, INVOKE),
            (update, 22, INVOKE)
        ]
    );
    assert_eq!(second, [(update, 21, INVOKE), (update, 22, INVOKE)]);
}

#[test]
fn fixed_and_late_updates_run_only_on_started_scripts() {
    let harness = Harness::install();
    let script = script_type(3);
    register(
        script,
        CallbackMask::CB_UPDATE | CallbackMask::CB_FIXED | CallbackMask::CB_LATE,
        false,
    );
    attach(script, 31);
    take_calls();

    harness.fixed_update();
    harness.late_update();
    assert_eq!(phase_calls(&take_calls()), Vec::new());

    harness.update();
    take_calls();
    harness.fixed_update();
    harness.late_update();
    assert_eq!(
        phase_calls(&take_calls()),
        [
            (ScriptDispatchPhase::FixedUpdate, 31, INVOKE),
            (ScriptDispatchPhase::LateUpdate, 31, INVOKE)
        ]
    );
}

#[test]
fn declared_callbacks_run_without_world_access_and_exclusive_ones_with_it() {
    let harness = Harness::install();
    let declared = script_type(4);
    let exclusive = script_type(5);
    register(declared, CallbackMask::CB_UPDATE | CallbackMask::CB_LATE, true);
    register(exclusive, CallbackMask::CB_UPDATE | CallbackMask::CB_LATE, false);
    attach(declared, 41);
    attach(exclusive, 51);
    take_calls();

    harness.update();
    harness.late_update();

    let calls = take_calls();
    let access = |handle: u64| -> Vec<bool> {
        calls
            .iter()
            .filter_map(|call| match *call {
                Call::Phase {
                    gc_handle,
                    world_access,
                    ..
                } if gc_handle == handle => Some(world_access),
                _ => None,
            })
            .collect()
    };
    assert_eq!(access(41), [false, false]);
    assert_eq!(access(51), [true, true]);
}

#[test]
fn scripts_registered_after_a_pass_join_the_next_one() {
    let harness = Harness::install();
    let first = script_type(6);
    register(first, CallbackMask::CB_UPDATE, true);
    attach(first, 61);
    harness.update();
    take_calls();

    let second = script_type(7);
    register(second, CallbackMask::CB_UPDATE, true);
    attach(second, 71);
    harness.update();

    let mut handles: Vec<u64> = phase_calls(&take_calls())
        .into_iter()
        .map(|(_, handle, _)| handle)
        .collect();
    handles.sort_unstable();
    assert_eq!(handles, [61, 71]);
}

#[test]
fn the_clock_moves_by_the_deltas_the_test_sets() {
    let harness = Harness::install();
    let start = time();
    assert_eq!(start.0, 0);

    assert_eq!(
        acacia_script_harness_set_delta_time(harness.handle, 0.5),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_script_harness_set_unscaled_delta_time(harness.handle, 0.25),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_script_harness_set_fixed_delta_time(harness.handle, 0.125),
        StatusCode::Ok
    );
    harness.update();
    harness.update();
    harness.fixed_update();
    harness.late_update();

    let (frames, total, unscaled_total, ticks, fixed_elapsed) = time();
    assert_eq!(frames, 2);
    assert_eq!(total, start.1 + 1.0);
    assert_eq!(unscaled_total, start.2 + 0.5);
    assert_eq!(ticks, start.3 + 1);
    assert_eq!(fixed_elapsed, start.4 + 0.125);
}

#[test]
fn time_steps_must_be_finite_and_not_negative_and_the_fixed_one_positive() {
    let harness = Harness::install();
    for seconds in [f32::NAN, f32::INFINITY, -0.5] {
        assert_eq!(
            acacia_script_harness_set_delta_time(harness.handle, seconds),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_script_harness_set_unscaled_delta_time(harness.handle, seconds),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_script_harness_set_fixed_delta_time(harness.handle, seconds),
            StatusCode::InvalidArgument
        );
    }
    assert_eq!(
        acacia_script_harness_set_delta_time(harness.handle, 0.0),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_script_harness_set_unscaled_delta_time(harness.handle, 0.0),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_script_harness_set_fixed_delta_time(harness.handle, 0.0),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_script_harness_set_delta_time(harness.handle + 1, 0.5),
        StatusCode::InvalidHandle
    );
}

#[test]
fn application_signals_reach_started_scripts() {
    let harness = Harness::install();
    let script = script_type(8);
    let signals = [
        (
            CallbackMask::CB_APPLICATION_QUIT,
            ScriptDispatchControl::ApplicationQuit,
        ),
        (
            CallbackMask::CB_APPLICATION_FOCUS_GAINED,
            ScriptDispatchControl::ApplicationFocusGained,
        ),
        (
            CallbackMask::CB_APPLICATION_FOCUS_LOST,
            ScriptDispatchControl::ApplicationFocusLost,
        ),
        (
            CallbackMask::CB_APPLICATION_SUSPENDED,
            ScriptDispatchControl::ApplicationSuspended,
        ),
        (
            CallbackMask::CB_APPLICATION_RESUMED,
            ScriptDispatchControl::ApplicationResumed,
        ),
        (CallbackMask::CB_LOW_MEMORY, ScriptDispatchControl::LowMemory),
    ];
    let mask = signals
        .iter()
        .fold(CallbackMask::CB_UPDATE, |mask, (bit, _)| mask | bit);
    register(script, mask, false);
    attach(script, 81);
    harness.update();
    take_calls();

    for (bit, control) in signals {
        let status = acacia_script_harness_application_signal(harness.handle, bit);
        assert_eq!(status, StatusCode::Ok, "{}", peek_last_error());
        assert_eq!(control_calls(&take_calls()), [(control, 81)]);
    }
    assert_eq!(
        acacia_script_harness_application_signal(harness.handle, CallbackMask::CB_UPDATE),
        StatusCode::InvalidArgument
    );
    assert_eq!(take_calls(), Vec::new());
}

#[test]
fn an_update_runs_on_disable_and_on_enable_when_a_node_changes_activity() {
    let harness = Harness::install();
    let script = script_type(11);
    register(script, CallbackMask::ALL.0, false);
    let node = attach(script, 111);
    harness.update();
    take_calls();

    write_world(|world| world.set_active(entity(node), false)).expect("the harness world is bound");
    harness.update();
    assert_eq!(control_calls(&take_calls()), [(ScriptDispatchControl::Disable, 111)]);

    write_world(|world| world.set_active(entity(node), true)).expect("the harness world is bound");
    harness.update();
    assert_eq!(control_calls(&take_calls()), [(ScriptDispatchControl::Enable, 111)]);
}

#[test]
fn destroy_runs_on_disable_then_on_destroy_and_refuses_a_dead_node() {
    let harness = Harness::install();
    let script = script_type(9);
    let mask = CallbackMask::CB_UPDATE | CallbackMask::CB_ON_DISABLE | CallbackMask::CB_DESTROY;
    register(script, mask, false);
    let node = attach(script, 91);
    harness.update();
    take_calls();

    assert_eq!(acacia_script_harness_destroy(harness.handle, node), StatusCode::Ok);
    assert_eq!(
        control_calls(&take_calls()),
        [
            (ScriptDispatchControl::Disable, 91),
            (ScriptDispatchControl::Destroy, 91)
        ]
    );
    harness.update();
    assert_eq!(phase_calls(&take_calls()), Vec::new());
    assert_eq!(
        acacia_script_harness_destroy(harness.handle, node),
        StatusCode::EntityDead
    );
}

#[test]
fn a_failed_pass_returns_an_error_naming_the_failure() {
    let harness = Harness::install();
    let script = script_type(10);
    register(script, CallbackMask::CB_UPDATE, true);
    attach(script, 101);
    FAIL_PHASES.store(true, Ordering::Release);

    let status = acacia_script_harness_update(harness.handle);

    assert_eq!(status, StatusCode::InternalError);
    assert!(peek_last_error().contains("FFI panic"), "{}", peek_last_error());
    assert_eq!(acacia_script_harness_uninstall(harness.handle), StatusCode::Ok);
}

/// `fields` as the binary value table the managed harness sends.
fn table_bytes(fields: &[(&str, Value)]) -> Vec<u8> {
    let table: Table = fields
        .iter()
        .map(|(key, value)| ((*key).to_owned(), value.clone()))
        .collect();
    encode_table(&table).expect("a test table encodes")
}

fn insert_resource(handle: u64, name: &str, table: &[u8]) -> StatusCode {
    // SAFETY: both pointers come from live slices of the lengths passed beside them.
    unsafe {
        acacia_script_harness_insert_resource(
            handle,
            name.as_ptr(),
            name.len() as i32,
            table.as_ptr(),
            table.len() as i32,
        )
    }
}

fn tag_names() -> Vec<String> {
    read_world(|world| world.resource::<TagSettings>().tags().to_vec()).expect("the harness world is bound")
}

#[test]
fn insert_resource_replaces_the_settings_its_key_names() {
    let harness = Harness::install();
    let tags = Value::Array(vec![Value::String("Enemy".into()), Value::String("Enemy.Boss".into())]);

    let status = insert_resource(harness.handle, "tags", &table_bytes(&[("tags", tags)]));

    assert_eq!(status, StatusCode::Ok, "{}", peek_last_error());
    assert_eq!(tag_names(), ["Enemy", "Enemy.Boss"]);
    let boss = read_world(|world| world.resource::<TagRegistry>().resolve("Enemy.Boss").is_ok());
    assert_eq!(
        boss,
        Some(true),
        "the settings apply as a game applies its settings file"
    );
}

#[test]
fn insert_resource_refuses_an_unknown_key_bad_fields_and_a_stale_handle() {
    let harness = Harness::install();
    let before = tag_names();
    let names = |tag: &str| table_bytes(&[("tags", Value::Array(vec![Value::String(tag.into())]))]);

    assert_eq!(
        insert_resource(harness.handle, "no-such-settings", &names("Enemy")),
        StatusCode::InvalidArgument
    );
    assert!(peek_last_error().contains("no-such-settings"), "{}", peek_last_error());
    assert_eq!(
        insert_resource(harness.handle, "tags", &[0xFF, 0x00]),
        StatusCode::InvalidArgument
    );
    assert!(peek_last_error().contains("do not decode"), "{}", peek_last_error());
    let not_a_list = table_bytes(&[("tags", Value::Integer(3))]);
    assert_eq!(
        insert_resource(harness.handle, "tags", &not_a_list),
        StatusCode::InvalidArgument
    );
    assert!(peek_last_error().contains("tags"), "{}", peek_last_error());
    assert_eq!(
        insert_resource(harness.handle + 1, "tags", &names("Enemy")),
        StatusCode::InvalidHandle
    );
    assert_eq!(tag_names(), before, "a refused insert leaves the settings as they were");
}

#[cfg(feature = "authoring")]
#[test]
fn add_component_refuses_an_unknown_kind_an_unregistered_one_a_dead_node_and_a_stale_handle() {
    let harness = Harness::install();
    let node = acacia_node_create_with_dimension(0);
    assert_ne!(node.0, 0, "{}", peek_last_error());

    assert_eq!(
        add_script_harness_component(harness.handle, node, u32::MAX),
        StatusCode::InvalidArgument
    );
    assert!(
        peek_last_error().contains("is not one this library knows"),
        "{}",
        peek_last_error()
    );
    // Zones register their node components when a world installs them, and
    // this harness world installs none.
    #[cfg(feature = "dimension-2d")]
    {
        const ZONE_2D: u32 = 72;
        assert_eq!(
            add_script_harness_component(harness.handle, node, ZONE_2D),
            StatusCode::InvalidArgument
        );
        assert!(
            peek_last_error().contains("has no node registration"),
            "{}",
            peek_last_error()
        );
    }
    assert_eq!(
        add_script_harness_component(harness.handle + 1, node, u32::MAX),
        StatusCode::InvalidHandle
    );
    assert_eq!(acacia_script_harness_destroy(harness.handle, node), StatusCode::Ok);
    assert_eq!(
        add_script_harness_component(harness.handle, node, u32::MAX),
        StatusCode::EntityDead
    );
}

#[cfg(all(feature = "authoring", feature = "dimension-2d"))]
#[test]
fn add_component_adds_the_component_a_kind_names_at_its_defaults() {
    const ZONE_2D: u32 = 72;
    let harness = Harness::install();
    write_world(acacia_zone::engine::install_zones).expect("the harness world is bound");
    let node = acacia_node_create_with_dimension(1);
    assert_ne!(node.0, 0, "{}", peek_last_error());

    assert_eq!(
        add_script_harness_component(harness.handle, node, ZONE_2D),
        StatusCode::Ok,
        "{}",
        peek_last_error()
    );
    let defaults = read_world(|world| {
        world
            .get_component::<acacia_zone::Zone2D>(entity(node))
            .map(|zone| (zone.priority(), zone.weight(), zone.layers()))
    })
    .expect("the harness world is bound");
    assert_eq!(defaults, Some((0, 1.0, acacia_zone::ZoneLayerMask::DEFAULT)));
}

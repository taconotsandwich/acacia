use acacia_core::engine::EntityBits;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use acacia_scripting_core::managed_dispatch::ManagedDispatchState;
use acacia_scripting_core::script_packet::{
    DispatchAttachmentEntry, DispatchControlRecord, DispatchLifecycleEntry, Opcode, PacketStatus, PacketView,
    ScriptDispatchControl,
};
use {
    acacia_script_fields::GCHandle,
    acacia_scripting_core::{
        CallbackMask, ManagedScriptEntry, ManagedScriptStore, ScriptDispatcher, ScriptSlot, ScriptTypeId, ScriptTypeMap,
    },
};

use super::super::response::MANAGED_PLAY_RESPONSE_RECORD_SIZE;
use super::super::*;

static TEST_LOCK: Mutex<()> = Mutex::new(());
static OBSERVED: Mutex<Vec<(ScriptDispatchControl, u64)>> = Mutex::new(Vec::new());
static FREED_HANDLES: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static FAIL_ON_AWAKE: AtomicBool = AtomicBool::new(false);
static FAIL_ON_BIND: AtomicBool = AtomicBool::new(false);
static RESPONSE_LEN: AtomicUsize = AtomicUsize::new(0);

const TYPE_A: &str = "Game.A";
const TYPE_B: &str = "Game.B";

extern "C" fn noop_managed_play_transition() -> i32 {
    0
}

unsafe extern "C" fn create_two_scripts(
    buf_ptr: *const u8,
    buf_len: i32,
    out_buf_ptr: *mut *mut u8,
    out_buf_len: *mut i32,
) -> i32 {
    // SAFETY: The host attach path passes the pointer and length of its live encoded request
    // `Vec<u8>`, which stays alive and unchanged for the call, so the slice covers exactly
    // `buf_len` initialized bytes.
    let request = unsafe { std::slice::from_raw_parts(buf_ptr, buf_len as usize) };
    let mut response = Vec::new();
    let mut offset = 0usize;
    let mut next_handle = 1000u64;
    while offset < request.len() {
        let entity_bits = u64::from_le_bytes(request[offset..offset + 8].try_into().unwrap());
        offset += 8;
        let name_len = u16::from_le_bytes(request[offset..offset + 2].try_into().unwrap()) as usize;
        offset += 2;
        let name = std::str::from_utf8(&request[offset..offset + name_len]).unwrap();
        offset += name_len;
        let fields_len = u32::from_le_bytes(request[offset..offset + 4].try_into().unwrap()) as usize;
        offset += 4 + fields_len;

        response.extend_from_slice(&entity_bits.to_le_bytes());
        response.extend_from_slice(&script_type_id_from_name(name).to_le_bytes());
        response.extend_from_slice(&next_handle.to_le_bytes());
        response.extend_from_slice(&(CallbackMask::CB_AWAKE | CallbackMask::CB_ON_ENABLE).to_le_bytes());
        response.extend_from_slice(&[0; 4]);
        next_handle += 1;
    }
    let count = response.len() / MANAGED_PLAY_RESPONSE_RECORD_SIZE;
    let len = response.len();
    RESPONSE_LEN.store(len, Ordering::Release);
    let ptr = Box::into_raw(response.into_boxed_slice()).cast::<u8>();
    // SAFETY: The host passes `&mut out_ptr` and `&mut out_len`, live locals aligned for `*mut u8`
    // and `i32`; the pointer written owns the boxed slice of exactly `len` bytes.
    unsafe {
        *out_buf_ptr = ptr;
        *out_buf_len = len as i32;
    }
    count as i32
}

unsafe extern "C" fn free_two_script_response(ptr: *mut u8) {
    if ptr.is_null() {
        return;
    }
    let len = RESPONSE_LEN.load(Ordering::Acquire);
    // SAFETY: `ptr` is the `Box<[u8]>` pointer `create_two_scripts` leaked with `into_boxed_slice`,
    // and `RESPONSE_LEN` holds that slice's length. The host frees each response once before the
    // next enter, and `TEST_LOCK` keeps other tests from overwriting `RESPONSE_LEN` meanwhile, so
    // the rebuilt box has the original layout.
    let response = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) };
    let handles = response
        .as_chunks::<MANAGED_PLAY_RESPONSE_RECORD_SIZE>()
        .0
        .iter()
        .map(|record| u64::from_le_bytes(record[16..24].try_into().unwrap()))
        .collect();
    *FREED_HANDLES.lock().unwrap() = handles;
}

/// # Safety
///
/// `packet_ptr` must point to `packet_len` writable bytes that hold a valid
/// request packet.
unsafe extern "C" fn capture_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: the caller passes `packet_len` writable bytes at `packet_ptr`.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = PacketView::decode_request(packet).unwrap();
    assert_eq!(request.header().opcode, Opcode::DispatchControl);
    let request_header = request.header();
    let controls = request
        .records::<DispatchControlRecord>(
            request_header.records_offset,
            request_header.record_count,
            "batch test controls",
        )
        .unwrap();
    let fail = controls.iter().any(|control| {
        (control.control == ScriptDispatchControl::Awake && FAIL_ON_AWAKE.swap(false, Ordering::AcqRel))
            || (control.control == ScriptDispatchControl::BindAttachment && FAIL_ON_BIND.swap(false, Ordering::AcqRel))
    });
    let mut observed = OBSERVED.lock().unwrap();
    for control in controls {
        if control.control == ScriptDispatchControl::BindAttachment {
            let entries = request
                .records::<DispatchAttachmentEntry>(
                    control.entries_offset,
                    control.entry_count,
                    "batch test attachments",
                )
                .unwrap();
            observed.extend(entries.iter().map(|entry| (control.control, entry.script_type_id)));
        } else {
            let entries = request
                .records::<DispatchLifecycleEntry>(
                    control.entries_offset,
                    control.entry_count,
                    "batch test lifecycle entries",
                )
                .unwrap();
            observed.extend(entries.iter().map(|entry| (control.control, entry.script_type_id)));
        }
    }
    drop(observed);

    let status = if fail {
        PacketStatus::FatalManaged
    } else {
        PacketStatus::Ok
    };
    crate::managed_scripts::test_support::write_test_dispatch_response(packet, request_header, status, false, "")
}

fn test_world() -> acacia_ecs::World {
    OBSERVED.lock().unwrap().clear();
    FREED_HANDLES.lock().unwrap().clear();
    FAIL_ON_AWAKE.store(false, Ordering::Release);
    FAIL_ON_BIND.store(false, Ordering::Release);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
        enter: create_two_scripts,
        begin_generation: noop_managed_play_transition,
        begin_exit: noop_managed_play_transition,
        exit: noop_managed_play_transition,
        free: free_two_script_response,
    });
    world.insert_resource(acacia_scripting_core::ScriptDispatchScope::new(
        acacia_script_cs::systems::run_script_dispatch_scope_dyn,
    ));
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(capture_dispatch);
    world.insert_resource(dispatcher);
    world.insert_resource(ManagedDispatchState::default());
    world.insert_resource(ManagedScriptStore::new());
    world.insert_resource(acacia_scripting_core::script_packet::ScriptStorageEpoch::default());

    let mask = CallbackMask(CallbackMask::CB_AWAKE | CallbackMask::CB_ON_ENABLE);
    let mut types = ScriptTypeMap::new();
    types.register(
        ScriptTypeId::from_raw_unchecked(script_type_id_from_name(TYPE_A)),
        TYPE_A.to_owned(),
        41,
        mask,
    );
    types.register(
        ScriptTypeId::from_raw_unchecked(script_type_id_from_name(TYPE_B)),
        TYPE_B.to_owned(),
        42,
        mask,
    );
    types.set_execution_order(ScriptTypeId::from_raw_unchecked(script_type_id_from_name(TYPE_A)), 100);
    types.set_execution_order(ScriptTypeId::from_raw_unchecked(script_type_id_from_name(TYPE_B)), -100);
    world.insert_resource(types);
    acacia_script_fields::PendingScriptFields::register(&mut world);
    world
}

fn add_pending(world: &mut acacia_ecs::World, entity: acacia_core::Entity, script_name: &str) {
    if let Some(mut pending) = world.get_component_mut::<acacia_script_fields::PendingScriptFields>(entity) {
        pending.insert_authored_fields(
            script_name.to_owned(),
            acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap(),
        );
        return;
    }
    let mut pending = acacia_script_fields::PendingScriptFields::default();
    pending.insert_authored_fields(
        script_name.to_owned(),
        acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap(),
    );
    world.add_component(entity, pending);
}

#[test]
fn pending_batch_runs_all_awake_before_enable_with_type_order() {
    let _guard = TEST_LOCK.lock().unwrap();
    let mut world = test_world();
    let entity = world.spawn();
    add_pending(&mut world, entity, TYPE_A);
    add_pending(&mut world, entity, TYPE_B);

    let report = attach_pending_managed_scripts_report(&mut world);

    assert_eq!((report.attached, report.failed), (2, 0));
    let a = script_type_id_from_name(TYPE_A);
    let b = script_type_id_from_name(TYPE_B);
    assert_eq!(
        *OBSERVED.lock().unwrap(),
        vec![
            (ScriptDispatchControl::BindAttachment, a),
            (ScriptDispatchControl::BindAttachment, b),
            (ScriptDispatchControl::Awake, b),
            (ScriptDispatchControl::Awake, a),
            (ScriptDispatchControl::Enable, b),
            (ScriptDispatchControl::Enable, a),
        ]
    );
    assert_eq!(*FREED_HANDLES.lock().unwrap(), vec![0, 0]);
}

#[test]
fn pending_batch_rolls_back_storage_and_keeps_response_handles_owned_on_failure() {
    let _guard = TEST_LOCK.lock().unwrap();
    let mut world = test_world();
    let first = world.spawn();
    let second = world.spawn();
    add_pending(&mut world, first, TYPE_A);
    add_pending(&mut world, second, TYPE_B);
    let second_bits = (u64::from(second.generation()) << 32) | u64::from(second.index());
    let type_b = ScriptTypeId::from_raw_unchecked(script_type_id_from_name(TYPE_B));
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            second,
            type_b,
            ManagedScriptEntry::new(
                ScriptSlot::new(GCHandle(999), second_bits, CallbackMask::NONE),
                Vec::new(),
            ),
            0,
        )
        .unwrap();
    acacia_scripting_core::managed_component::attach(&mut world, second, type_b, true);

    let report = attach_pending_managed_scripts_report(&mut world);

    assert_eq!((report.attached, report.failed), (0, 2));
    let store = world.resource::<ManagedScriptStore>();
    assert!(!store.contains(
        first,
        ScriptTypeId::from_raw_unchecked(script_type_id_from_name(TYPE_A))
    ));
    assert_eq!(store.get(second, type_b).unwrap().slot().gc_handle, 999);
    assert_eq!(*FREED_HANDLES.lock().unwrap(), vec![1000, 1001]);
    assert!(OBSERVED.lock().unwrap().is_empty());
    assert!(
        world
            .get_component::<acacia_script_fields::PendingScriptFields>(first)
            .is_some()
    );
    assert!(
        world
            .get_component::<acacia_script_fields::PendingScriptFields>(second)
            .is_some()
    );
}

#[test]
fn pending_batch_rolls_back_storage_and_handles_after_lifecycle_panic() {
    let _guard = TEST_LOCK.lock().unwrap();
    let mut world = test_world();
    let entity = world.spawn();
    add_pending(&mut world, entity, TYPE_A);
    add_pending(&mut world, entity, TYPE_B);
    FAIL_ON_AWAKE.store(true, Ordering::Release);

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        attach_pending_managed_scripts_report(&mut world)
    }));

    assert!(result.is_err());
    let store = world.resource::<ManagedScriptStore>();
    assert!(!store.contains(
        entity,
        ScriptTypeId::from_raw_unchecked(script_type_id_from_name(TYPE_A))
    ));
    assert!(!store.contains(
        entity,
        ScriptTypeId::from_raw_unchecked(script_type_id_from_name(TYPE_B))
    ));
    assert_eq!(*FREED_HANDLES.lock().unwrap(), vec![1000, 1001]);
    assert!(
        world
            .get_component::<acacia_script_fields::PendingScriptFields>(entity)
            .is_some()
    );
}

#[test]
fn pending_batch_response_releases_every_handle_after_partial_bind_fatal() {
    let _guard = TEST_LOCK.lock().unwrap();
    let mut world = test_world();
    let entity = world.spawn();
    add_pending(&mut world, entity, TYPE_A);
    add_pending(&mut world, entity, TYPE_B);
    FAIL_ON_BIND.store(true, Ordering::Release);

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        attach_pending_managed_scripts_report(&mut world)
    }));

    assert!(result.is_err());
    let store = world.resource::<ManagedScriptStore>();
    assert!(!store.contains(
        entity,
        ScriptTypeId::from_raw_unchecked(script_type_id_from_name(TYPE_A))
    ));
    assert!(!store.contains(
        entity,
        ScriptTypeId::from_raw_unchecked(script_type_id_from_name(TYPE_B))
    ));
    assert_eq!(*FREED_HANDLES.lock().unwrap(), vec![1000, 1001]);
    assert!(
        world
            .get_component::<acacia_script_fields::PendingScriptFields>(entity)
            .is_some()
    );
}

/// A native component a script can require, added by the node registry.
struct Listener;

impl acacia_ecs::Component for Listener {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::never();

    fn name() -> &'static str {
        "Listener"
    }
}

const LISTENER_KEY: &str = "acacia.component.Listener";

fn register_listener(world: &mut acacia_ecs::World) {
    world.register_component::<Listener>("Listener");
    let mut registry = acacia_node::NodeComponentRegistry::new();
    registry.register_custom(acacia_node::NodeComponentDescriptor::new(
        "Listener",
        acacia_core::ComponentTypeId::of::<Listener>(),
        std::sync::Arc::new(
            |world: &mut acacia_ecs::World, entity: acacia_core::Entity, _: &acacia_binary::Value| {
                world.add_component(entity, Listener);
                Ok(())
            },
        ),
        Vec::new(),
    ));
    world.insert_resource(registry);
}

#[test]
fn runtime_attach_adds_a_missing_required_script() {
    let _guard = TEST_LOCK.lock().unwrap();
    let mut world = test_world();
    let a = ScriptTypeId::from_raw_unchecked(script_type_id_from_name(TYPE_A));
    let b = ScriptTypeId::from_raw_unchecked(script_type_id_from_name(TYPE_B));
    world
        .resource_mut::<ScriptTypeMap>()
        .set_required_components(b, vec![a]);
    let entity = world.spawn();
    add_pending(&mut world, entity, TYPE_B);

    let report = attach_pending_managed_scripts_report(&mut world);

    assert_eq!((report.attached, report.failed), (2, 0), "{:?}", report.failed_details);
    let store = world.resource::<ManagedScriptStore>();
    assert!(store.contains(entity, a));
    assert!(store.contains(entity, b));
    assert!(
        world
            .get_component::<acacia_script_fields::PendingScriptFields>(entity)
            .is_none()
    );
}

#[test]
fn runtime_attach_adds_a_missing_required_native_component() {
    let _guard = TEST_LOCK.lock().unwrap();
    let mut world = test_world();
    register_listener(&mut world);
    let b = ScriptTypeId::from_raw_unchecked(script_type_id_from_name(TYPE_B));
    world
        .resource_mut::<ScriptTypeMap>()
        .set_required_native_components(b, vec![LISTENER_KEY.to_owned()]);
    let entity = world.spawn();
    add_pending(&mut world, entity, TYPE_A);
    add_pending(&mut world, entity, TYPE_B);

    let report = attach_pending_managed_scripts_report(&mut world);

    assert_eq!((report.attached, report.failed), (2, 0), "{:?}", report.failed_details);
    assert!(world.get_component::<Listener>(entity).is_some());
    assert!(world.resource::<ManagedScriptStore>().contains(entity, b));
}

#[test]
fn runtime_attach_fails_a_script_whose_requirement_cannot_be_added() {
    let _guard = TEST_LOCK.lock().unwrap();
    let mut world = test_world();
    register_listener(&mut world);
    let b = ScriptTypeId::from_raw_unchecked(script_type_id_from_name(TYPE_B));
    world
        .resource_mut::<ScriptTypeMap>()
        .set_required_native_components(b, vec!["acacia.component.Missing".to_owned()]);
    let entity = world.spawn();
    add_pending(&mut world, entity, TYPE_B);

    let report = attach_pending_managed_scripts_report(&mut world);

    assert_eq!((report.attempted, report.attached, report.failed), (1, 0, 1));
    assert_eq!(report.waiting, Vec::<String>::new());
    assert!(
        report.failed_details[0].contains("acacia.component.Missing"),
        "{:?}",
        report.failed_details
    );
    assert!(OBSERVED.lock().unwrap().is_empty());
    assert!(
        world
            .get_component::<acacia_script_fields::PendingScriptFields>(entity)
            .is_some()
    );
}

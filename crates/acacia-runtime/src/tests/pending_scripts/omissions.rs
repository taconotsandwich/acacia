use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};

use acacia_scripting_core::{
    CallbackMask, ManagedScriptStore, ScriptDispatcher, ScriptTypeId, ScriptTypeMap,
    managed_dispatch::ManagedDispatchState,
};

use super::super::response::MANAGED_PLAY_RESPONSE_RECORD_SIZE;
use super::super::*;

const ENTER_OMIT_ALL: u8 = 0;
const ENTER_RETURN_A: u8 = 1;
const ENTER_RETURN_REGISTERED: u8 = 2;
const TYPE_A: &str = "Game.RegisteredA";
const TYPE_B: &str = "Game.RegisteredB";
const TYPE_MISSING: &str = "Game.Missing";
const TYPE_QUARANTINED: &str = "Game.Quarantined";
const RESPONSE_CAPACITY: usize = MANAGED_PLAY_RESPONSE_RECORD_SIZE * 3;

static TEST_LOCK: Mutex<()> = Mutex::new(());
static ENTER_MODE: AtomicU8 = AtomicU8::new(ENTER_OMIT_ALL);
static FREED_HANDLES: Mutex<Vec<u64>> = Mutex::new(Vec::new());

unsafe extern "C" fn classified_enter(
    buf_ptr: *const u8,
    buf_len: i32,
    out_buf_ptr: *mut *mut u8,
    out_buf_len: *mut i32,
) -> i32 {
    // SAFETY: The host attach path passes the pointer and length of its live encoded request
    // `Vec<u8>`, so `buf_len` initialized bytes stay readable at `buf_ptr` for this call.
    let request = unsafe { std::slice::from_raw_parts(buf_ptr, buf_len as usize) };
    let mode = ENTER_MODE.load(Ordering::Acquire);
    let mut response = Box::new([0u8; RESPONSE_CAPACITY]);
    let mut request_offset = 0usize;
    let mut response_count = 0usize;
    while request_offset < request.len() {
        let entity_bits = u64::from_le_bytes(request[request_offset..request_offset + 8].try_into().unwrap());
        request_offset += 8;
        let name_len = u16::from_le_bytes(request[request_offset..request_offset + 2].try_into().unwrap()) as usize;
        request_offset += 2;
        let name = std::str::from_utf8(&request[request_offset..request_offset + name_len]).unwrap();
        request_offset += name_len;
        let fields_len = u32::from_le_bytes(request[request_offset..request_offset + 4].try_into().unwrap()) as usize;
        request_offset += 4 + fields_len;

        let should_return = match mode {
            ENTER_RETURN_A => name == TYPE_A,
            ENTER_RETURN_REGISTERED => name == TYPE_A || name == TYPE_B,
            _ => false,
        };
        if !should_return {
            continue;
        }

        let response_offset = response_count * MANAGED_PLAY_RESPONSE_RECORD_SIZE;
        response[response_offset..response_offset + 8].copy_from_slice(&entity_bits.to_le_bytes());
        response[response_offset + 8..response_offset + 16]
            .copy_from_slice(&script_type_id_from_name(name).to_le_bytes());
        response[response_offset + 16..response_offset + 24]
            .copy_from_slice(&(1000 + response_count as u64).to_le_bytes());
        response_count += 1;
    }

    if response_count == 0 {
        // SAFETY: Both out-pointers are the host's live `&mut out_ptr` and `&mut out_len` locals,
        // aligned for `*mut u8` and `i32`. A null pointer with length 0 is the empty response the
        // host accepts and never frees.
        unsafe {
            out_buf_ptr.write(std::ptr::null_mut());
            out_buf_len.write(0);
        }
        return 0;
    }

    let response_len = response_count * MANAGED_PLAY_RESPONSE_RECORD_SIZE;
    // SAFETY: The out-pointers are the host's live, aligned `&mut out_ptr` and `&mut out_len`
    // locals. The written pointer owns the leaked `[u8; RESPONSE_CAPACITY]` box, and `response_len`
    // is at most that capacity because the indexing above stays in bounds.
    unsafe {
        out_buf_ptr.write(Box::into_raw(response).cast::<u8>());
        out_buf_len.write(response_len as i32);
    }
    response_count as i32
}

unsafe extern "C" fn free_classified_response(ptr: *mut u8) {
    if ptr.is_null() {
        return;
    }
    // SAFETY: A non-null `ptr` only ever comes from `Box::into_raw` of the `Box<[u8;
    // RESPONSE_CAPACITY]>` in `classified_enter`, and the host frees each response once, so
    // rebuilding that exact box type returns the allocation with its original layout.
    let response = unsafe { Box::from_raw(ptr.cast::<[u8; RESPONSE_CAPACITY]>()) };
    let handles = response
        .as_chunks::<MANAGED_PLAY_RESPONSE_RECORD_SIZE>()
        .0
        .iter()
        .map(|record| u64::from_le_bytes(record[16..24].try_into().unwrap()))
        .filter(|handle| *handle != 0);
    FREED_HANDLES.lock().unwrap().extend(handles);
}

extern "C" fn noop_managed_play_transition() -> i32 {
    0
}

fn test_world(registered_names: &[&str]) -> acacia_ecs::World {
    FREED_HANDLES.lock().unwrap().clear();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
        enter: classified_enter,
        begin_generation: noop_managed_play_transition,
        begin_exit: noop_managed_play_transition,
        exit: noop_managed_play_transition,
        free: free_classified_response,
    });
    world.insert_resource(acacia_scripting_core::ScriptDispatchScope::new(
        acacia_script_cs::systems::run_script_dispatch_scope_dyn,
    ));
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(crate::managed_scripts::test_support::accept_dispatch_packet);
    world.insert_resource(dispatcher);
    world.insert_resource(ManagedDispatchState::default());
    world.insert_resource(ManagedScriptStore::new());
    world.insert_resource(acacia_scripting_core::script_packet::ScriptStorageEpoch::default());

    let mut script_types = ScriptTypeMap::new();
    for (index, name) in registered_names.iter().enumerate() {
        script_types.register(
            ScriptTypeId::from_raw_unchecked(script_type_id_from_name(name)),
            (*name).to_owned(),
            41 + index as u64,
            CallbackMask::NONE,
        );
    }
    world.insert_resource(script_types);
    acacia_script_fields::PendingScriptFields::register(&mut world);
    world
}

fn add_pending(world: &mut acacia_ecs::World, entity: acacia_core::Entity, script_names: &[&str]) {
    let mut pending = acacia_script_fields::PendingScriptFields::default();
    for name in script_names {
        pending.insert_authored_fields(
            (*name).to_owned(),
            acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap(),
        );
    }
    world.add_component(entity, pending);
}

fn pending_names(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Vec<String> {
    let mut names = world
        .get_component::<acacia_script_fields::PendingScriptFields>(entity)
        .map(|pending| pending.scripts.keys().cloned().collect::<Vec<_>>())
        .unwrap_or_default();
    names.sort();
    names
}

#[test]
fn a_script_the_registry_confirms_as_missing_waits() {
    let _serial = TEST_LOCK.lock().unwrap();
    ENTER_MODE.store(ENTER_OMIT_ALL, Ordering::Release);
    let mut world = test_world(&[]);
    let entity = world.spawn();
    add_pending(&mut world, entity, &[TYPE_MISSING]);

    let report = attach_pending_managed_scripts_report(&mut world);

    assert_eq!((report.attempted, report.attached, report.failed), (1, 0, 0));
    assert_eq!(report.failed_details, Vec::<String>::new());
    assert_eq!(report.waiting.len(), 1);
    assert!(report.waiting[0].contains("no registered managed script factory"));
    assert_eq!(pending_names(&world, entity), vec![TYPE_MISSING]);

    match crate::route_pending_scripts(&mut world) {
        Err(crate::PendingScriptRoutingError::Unroutable(detail)) => assert!(detail.contains(TYPE_MISSING), "{detail}"),
        _ => panic!("a script that waits warns and stops nothing"),
    }
}

#[test]
fn registered_script_omission_is_fatal_to_boot_policy() {
    let _serial = TEST_LOCK.lock().unwrap();
    ENTER_MODE.store(ENTER_OMIT_ALL, Ordering::Release);
    let mut world = test_world(&[TYPE_A]);
    let entity = world.spawn();
    add_pending(&mut world, entity, &[TYPE_A]);

    let report = attach_pending_managed_scripts_report(&mut world);

    assert_eq!((report.attempted, report.attached, report.failed), (1, 0, 1));
    assert_eq!(report.waiting, Vec::<String>::new());
    assert!(report.failed_details[0].contains("registered managed script omitted its play-enter response record"));
    assert_eq!(pending_names(&world, entity), vec![TYPE_A]);

    let routing = crate::route_pending_scripts(&mut world);
    let detail = match routing {
        Err(crate::PendingScriptRoutingError::Fatal(detail)) => detail,
        _ => panic!("a registered script omission must be a fatal routing outcome"),
    };
    assert!(detail.contains("registered managed script omitted"));
    assert_eq!(
        crate::absorb_unroutable_scripts(&mut world, Err(crate::PendingScriptRoutingError::Fatal(detail.clone())),),
        Err(detail)
    );
}

#[test]
fn mixed_batch_attaches_registered_script_and_preserves_missing_factory() {
    let _serial = TEST_LOCK.lock().unwrap();
    ENTER_MODE.store(ENTER_RETURN_A, Ordering::Release);
    let mut world = test_world(&[TYPE_A]);
    let entity = world.spawn();
    add_pending(&mut world, entity, &[TYPE_A, TYPE_MISSING]);

    let report = attach_pending_managed_scripts_report(&mut world);

    assert_eq!((report.attempted, report.attached, report.failed), (2, 1, 0));
    assert_eq!(report.waiting.len(), 1);
    assert!(world.resource::<ManagedScriptStore>().contains(
        entity,
        ScriptTypeId::from_raw_unchecked(script_type_id_from_name(TYPE_A))
    ));
    assert_eq!(pending_names(&world, entity), vec![TYPE_MISSING]);
    assert!(FREED_HANDLES.lock().unwrap().is_empty());
}

/// The report is what a warning is compared by, so a script that attaches
/// beside those that wait must not change what it says of them.
#[test]
fn the_same_waiting_scripts_give_the_same_diagnostic() {
    let _serial = TEST_LOCK.lock().unwrap();
    ENTER_MODE.store(ENTER_RETURN_A, Ordering::Release);
    let mut world = test_world(&[TYPE_A]);
    for name in [TYPE_A, TYPE_MISSING, TYPE_MISSING] {
        let entity = world.spawn();
        add_pending(&mut world, entity, &[name]);
    }

    let beside_an_attach = attach_pending_managed_scripts_report(&mut world);
    let alone = attach_pending_managed_scripts_report(&mut world);

    assert_eq!((beside_an_attach.attached, alone.attached), (1, 0));
    assert_eq!(alone.waiting.len(), 2);
    assert_eq!(beside_an_attach.waiting_diagnostic(), alone.waiting_diagnostic());
}

/// A quarantined type is dropped from the engine registry, so once the managed
/// host stops creating instances for it the response that omits it must reach
/// the same individually recoverable lane a deleted script takes: the authored
/// fields survive for the reload that repairs the type, and routing never turns
/// the omission into a fatal registry-identity failure.
#[test]
fn quarantined_script_omission_is_recoverable_beside_a_registered_attach() {
    let _serial = TEST_LOCK.lock().unwrap();
    ENTER_MODE.store(ENTER_RETURN_A, Ordering::Release);
    let mut world = test_world(&[TYPE_A]);
    let mut quarantine = acacia_scripting_core::ScriptQuarantine::default();
    quarantine.replace([acacia_script_fields::QuarantinedScript::new(
        TYPE_QUARANTINED,
        "script type changed its woven layout fingerprint during live reload",
    )]);
    world.insert_resource(quarantine);
    let entity = world.spawn();
    add_pending(&mut world, entity, &[TYPE_A, TYPE_QUARANTINED]);

    let report = attach_pending_managed_scripts_report(&mut world);

    assert_eq!((report.attempted, report.attached, report.failed), (2, 1, 0));
    assert_eq!(report.waiting.len(), 1);
    assert!(report.waiting[0].contains("no registered managed script factory"));
    assert!(world.resource::<ManagedScriptStore>().contains(
        entity,
        ScriptTypeId::from_raw_unchecked(script_type_id_from_name(TYPE_A))
    ));
    assert_eq!(pending_names(&world, entity), vec![TYPE_QUARANTINED]);

    assert!(
        !matches!(
            crate::route_pending_scripts(&mut world),
            Err(crate::PendingScriptRoutingError::Fatal(_))
        ),
        "a quarantined script's omission must not be a fatal routing outcome"
    );
    assert_eq!(pending_names(&world, entity), vec![TYPE_QUARANTINED]);
}

#[test]
fn registered_partial_response_rolls_back_then_pending_fields_retry() {
    let _serial = TEST_LOCK.lock().unwrap();
    ENTER_MODE.store(ENTER_RETURN_A, Ordering::Release);
    let mut world = test_world(&[TYPE_A, TYPE_B]);
    let entity = world.spawn();
    add_pending(&mut world, entity, &[TYPE_A, TYPE_B]);

    let first = attach_pending_managed_scripts_report(&mut world);

    assert_eq!((first.attempted, first.attached, first.failed), (2, 0, 2));
    assert_eq!(first.waiting, Vec::<String>::new());
    assert!(
        first
            .failed_details
            .iter()
            .any(|detail| detail.contains("registered managed script omitted"))
    );
    assert!(!world.resource::<ManagedScriptStore>().contains(
        entity,
        ScriptTypeId::from_raw_unchecked(script_type_id_from_name(TYPE_A))
    ));
    assert_eq!(pending_names(&world, entity), vec![TYPE_A, TYPE_B]);
    assert_eq!(*FREED_HANDLES.lock().unwrap(), vec![1000]);

    FREED_HANDLES.lock().unwrap().clear();
    ENTER_MODE.store(ENTER_RETURN_REGISTERED, Ordering::Release);
    let retry = attach_pending_managed_scripts_report(&mut world);

    assert_eq!((retry.attempted, retry.attached, retry.failed), (2, 2, 0));
    assert!(
        world
            .get_component::<acacia_script_fields::PendingScriptFields>(entity)
            .is_none()
    );
    assert!(FREED_HANDLES.lock().unwrap().is_empty());
}

#[test]
fn mixed_missing_and_registered_omission_rejects_the_whole_batch() {
    let _serial = TEST_LOCK.lock().unwrap();
    ENTER_MODE.store(ENTER_RETURN_A, Ordering::Release);
    let mut world = test_world(&[TYPE_A, TYPE_B]);
    let entity = world.spawn();
    add_pending(&mut world, entity, &[TYPE_A, TYPE_B, TYPE_MISSING]);

    let report = attach_pending_managed_scripts_report(&mut world);

    assert_eq!((report.attempted, report.attached, report.failed), (3, 0, 2));
    assert_eq!(report.failed_details.len(), 2);
    assert_eq!(report.waiting.len(), 1);
    assert!(report.waiting[0].contains("no registered managed script factory"));
    assert!(
        report
            .failed_details
            .iter()
            .any(|detail| detail.contains("registered managed script omitted"))
    );
    assert!(!world.resource::<ManagedScriptStore>().contains(
        entity,
        ScriptTypeId::from_raw_unchecked(script_type_id_from_name(TYPE_A))
    ));
    assert_eq!(pending_names(&world, entity), vec![TYPE_MISSING, TYPE_A, TYPE_B]);
    assert_eq!(*FREED_HANDLES.lock().unwrap(), vec![1000]);
}

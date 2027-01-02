use acacia_core::engine::EntityBits;
use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use acacia_scripting_core::managed_dispatch::{ActiveManagedDispatchSerial, ManagedDispatchState};
use acacia_scripting_core::script_packet::{
    DispatchControlRecord, DispatchLifecycleEntry, Opcode, PACKET_FLAG_FATAL, PACKET_FLAG_RESPONSE,
    PACKET_HEADER_BYTES, PacketHeader, PacketStatus, PacketView, ScriptDispatchControl, ScriptStorageEpoch,
};
use acacia_scripting_core::script_teardown::register_detach_hook;
use acacia_scripting_core::{
    CallbackMask, FfiEntity, FfiGCHandle, FfiScriptTypeId, ManagedScriptStore, ScriptDispatcher, ScriptTypeId,
    ScriptTypeMap, StatusCode,
};

use crate::ffi::script::packet;

use super::{AttachPanicCleanup, attach_script_requests};

static TEST_LOCK: Mutex<()> = Mutex::new(());
static FAIL_AWAKE: AtomicBool = AtomicBool::new(false);
static CONTROLS: Mutex<Vec<ScriptDispatchControl>> = Mutex::new(Vec::new());

/// A detach hook's call: the entity, the script type, and the handle of the
/// attachment it was given.
type Detached = (acacia_core::Entity, u64, u64);

thread_local! {
    static DETACHED: RefCell<Vec<Detached>> = const { RefCell::new(Vec::new()) };
    /// The controls the host had when the first hook ran.
    static CONTROLS_BEFORE_HOOKS: RefCell<Vec<ScriptDispatchControl>> = const { RefCell::new(Vec::new()) };
    static HOOK_FAILS: Cell<bool> = const { Cell::new(false) };
    /// Whether what an `OnAwake` queues fails once the callback is over.
    static AWAKE_QUEUES_FAILURE: Cell<bool> = const { Cell::new(false) };
}

const TYPE_A: u64 = 0xa1;
const TYPE_B: u64 = 0xb2;

unsafe extern "C" fn capture_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: this mock is only installed as `ScriptDispatcher::dispatch_packet`, which every
    // native crossing (`managed_dispatch::response::invoke`, `ManagedPhasePacket`,
    // `ManagedControlPacket`) calls with the non-null pointer and exact length of its own packet
    // Vec, mutably borrowed for the call, so the bytes are initialized, writable, and exclusive to
    // this callback; u8 needs no alignment.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = PacketView::decode_request(packet).unwrap();
    assert_eq!(request.header().opcode, Opcode::DispatchControl);
    let header = request.header();
    let controls = request
        .records::<DispatchControlRecord>(header.records_offset, header.record_count, "attach batch test controls")
        .unwrap();
    let mut fail = false;
    for control in controls {
        CONTROLS.lock().unwrap().push(control.control);
        if control.control == ScriptDispatchControl::Awake && AWAKE_QUEUES_FAILURE.take() {
            acacia_scripting_core::script_commands::push_world_command(|_| panic!("a queued command fails"));
        }
        if control.control == ScriptDispatchControl::Awake && FAIL_AWAKE.swap(false, Ordering::AcqRel) {
            let entry = request
                .records::<DispatchLifecycleEntry>(
                    control.entries_offset,
                    control.entry_count,
                    "attach batch test lifecycle",
                )
                .unwrap()[0];
            acacia_scripting_core::ffi::world_ptr::with_world_mut(|world| {
                packet::seed_script_owner_revision_for_test(world, entry.entity_bits, entry.script_type_id);
            })
            .expect("managed callback has world access");
            fail = true;
        }
    }

    let status = if fail {
        PacketStatus::FatalManaged
    } else {
        PacketStatus::Ok
    };
    packet.fill(0);
    let (flags, used_bytes, payload_offset, payload_length) = if fail {
        let detail = b"fatal managed attach test response";
        packet[PACKET_HEADER_BYTES..PACKET_HEADER_BYTES + detail.len()].copy_from_slice(detail);
        let used_bytes = u32::try_from(PACKET_HEADER_BYTES + detail.len()).unwrap();
        (
            PACKET_FLAG_RESPONSE | PACKET_FLAG_FATAL,
            used_bytes,
            PACKET_HEADER_BYTES as u32,
            detail.len() as u32,
        )
    } else {
        (PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES as u32, 0, 0)
    };
    PacketHeader {
        opcode: header.opcode,
        flags,
        status,
        used_bytes,
        required_bytes: used_bytes,
        record_count: 0,
        records_offset: 0,
        payload_offset,
        payload_length,
        request_id: header.request_id,
        transaction_id: 0,
        storage_epoch: header.storage_epoch,
    }
    .encode(packet)
    .unwrap();
    u32::from(status)
}

fn register_type(types: &mut ScriptTypeMap, id: u64, mask: CallbackMask) {
    types.register(
        ScriptTypeId::from_raw_unchecked(id),
        format!("Game.Script{id}"),
        0x4182_0000_0000_0000 | id,
        mask,
    );
}

fn test_world(mask: CallbackMask) -> acacia_ecs::World {
    FAIL_AWAKE.store(false, Ordering::Release);
    CONTROLS.lock().unwrap().clear();
    let mut world = acacia_ecs::World::new();
    let mut types = ScriptTypeMap::new();
    register_type(&mut types, TYPE_A, mask);
    register_type(&mut types, TYPE_B, mask);
    world.insert_resource(types);
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(capture_dispatch);
    world.insert_resource(dispatcher);
    world.insert_resource(ManagedDispatchState::default());
    world.insert_resource(ScriptStorageEpoch::default());
    crate::systems::index::ensure_dispatch_index(&mut world);
    world
}

fn request(entity: acacia_core::Entity, type_id: u64, handle: u64) -> (FfiEntity, FfiScriptTypeId, FfiGCHandle) {
    (FfiEntity::from(entity), FfiScriptTypeId(type_id), FfiGCHandle(handle))
}

#[test]
fn active_dispatch_rejects_nonempty_batch_before_staging() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut world = test_world(CallbackMask::NONE);
    let entity = world.spawn();
    world.insert_resource(ActiveManagedDispatchSerial::new(7).unwrap());

    assert_eq!(
        attach_script_requests(
            &mut world,
            &[request(entity, TYPE_A, 0xa11ce)],
            AttachPanicCleanup::ManagedResponse,
        ),
        Err((0, StatusCode::InternalError))
    );
    assert_eq!(
        acacia_scripting_core::error_buffer::peek_last_error(),
        "script attach cannot run during a managed callback dispatch"
    );
    assert!(world.get_resource::<ManagedScriptStore>().is_none());
    assert!(world.resource::<crate::systems::ScriptDispatchIndex>().is_empty());
    assert!(!packet::script_owner_revision_exists_for_test(
        &world,
        FfiEntity::from(entity).0,
        TYPE_A,
    ));
    assert!(attach_script_requests(&mut world, &[], AttachPanicCleanup::ManagedResponse,).is_ok());
}

#[test]
fn first_store_attachment_updates_an_existing_empty_dispatch_index() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut world = test_world(CallbackMask::NONE);
    let entity = world.spawn();

    attach_script_requests(
        &mut world,
        &[request(entity, TYPE_A, 101)],
        AttachPanicCleanup::ManagedResponse,
    )
    .unwrap();

    assert_eq!(world.resource::<crate::systems::ScriptDispatchIndex>().len(), 1);
}

#[test]
fn reversed_required_scripts_stage_in_dependency_order() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut world = test_world(CallbackMask::NONE);
    world.resource_mut::<ScriptTypeMap>().set_required_components(
        ScriptTypeId::from_raw_unchecked(TYPE_B),
        vec![ScriptTypeId::from_raw_unchecked(TYPE_A)],
    );
    let entity = world.spawn();

    attach_script_requests(
        &mut world,
        &[request(entity, TYPE_B, 202), request(entity, TYPE_A, 201)],
        AttachPanicCleanup::ManagedResponse,
    )
    .unwrap();

    let store = world.resource::<ManagedScriptStore>();
    let a_sequence = store
        .get(entity, ScriptTypeId::from_raw_unchecked(TYPE_A))
        .unwrap()
        .insertion_sequence();
    let b_sequence = store
        .get(entity, ScriptTypeId::from_raw_unchecked(TYPE_B))
        .unwrap()
        .insertion_sequence();
    assert!(a_sequence < b_sequence);
}

#[test]
fn missing_and_cyclic_requirements_leave_no_partial_storage() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut missing_world = test_world(CallbackMask::NONE);
    missing_world.resource_mut::<ScriptTypeMap>().set_required_components(
        ScriptTypeId::from_raw_unchecked(TYPE_B),
        vec![ScriptTypeId::from_raw_unchecked(TYPE_A)],
    );
    let missing_entity = missing_world.spawn();
    assert_eq!(
        attach_script_requests(
            &mut missing_world,
            &[request(missing_entity, TYPE_B, 301)],
            AttachPanicCleanup::ManagedResponse,
        ),
        Err((0, StatusCode::MissingRequiredComponent))
    );
    assert_eq!(
        missing_world
            .get_resource::<ManagedScriptStore>()
            .map_or(0, |store| store.len()),
        0
    );

    let mut cycle_world = test_world(CallbackMask::NONE);
    cycle_world.resource_mut::<ScriptTypeMap>().set_required_components(
        ScriptTypeId::from_raw_unchecked(TYPE_A),
        vec![ScriptTypeId::from_raw_unchecked(TYPE_B)],
    );
    cycle_world.resource_mut::<ScriptTypeMap>().set_required_components(
        ScriptTypeId::from_raw_unchecked(TYPE_B),
        vec![ScriptTypeId::from_raw_unchecked(TYPE_A)],
    );
    let cycle_entity = cycle_world.spawn();
    assert_eq!(
        attach_script_requests(
            &mut cycle_world,
            &[request(cycle_entity, TYPE_A, 401), request(cycle_entity, TYPE_B, 402),],
            AttachPanicCleanup::ManagedResponse,
        ),
        Err((0, StatusCode::MissingRequiredComponent))
    );
    assert_eq!(
        cycle_world
            .get_resource::<ManagedScriptStore>()
            .map_or(0, |store| store.len()),
        0
    );
}

#[test]
fn one_off_fatal_cleans_native_ownership_without_a_second_managed_crossing() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut world = test_world(CallbackMask(CallbackMask::CB_AWAKE));
    let entity = world.spawn();
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    FAIL_AWAKE.store(true, Ordering::Release);
    acacia_scripting_core::ffi::world_ptr::enter_world(&mut world, |scope| {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            scope.with_mut(|world| {
                super::super::acacia_script_attach_to_world(
                    world,
                    FfiEntity::from(entity),
                    FfiScriptTypeId(TYPE_A),
                    FfiGCHandle(501),
                )
            })
        }));

        assert!(result.is_err());
        scope.with_mut(|world| {
            assert!(
                !world
                    .resource::<ManagedScriptStore>()
                    .contains(entity, ScriptTypeId::from_raw_unchecked(TYPE_A))
            );
        });
        scope.with_mut(|world| {
            assert_eq!(world.resource::<crate::systems::ScriptDispatchIndex>().len(), 0);
        });
        scope.with_mut(|world| {
            assert!(!packet::script_owner_revision_exists_for_test(
                world,
                entity_bits,
                TYPE_A,
            ));
        });
        let controls = CONTROLS.lock().unwrap().clone();
        assert_eq!(
            controls,
            vec![ScriptDispatchControl::BindAttachment, ScriptDispatchControl::Awake,]
        );
        scope.with_mut(|world| {
            assert!(acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(
                world
            ))
        });
        scope.with_mut(|world| assert_eq!(world.resource::<ManagedDispatchState>().crossing_count(), 2));
    })
    .expect("no world is bound");
}

/// A world whose host takes `OnAwake`, and a detach hook that records its calls.
fn hooked_world() -> acacia_ecs::World {
    struct Package;
    register_detach_hook::<Package>(|world, entity, script_type, attachment_identity| {
        let handle = {
            let store = world.resource::<ManagedScriptStore>();
            let entry = store.get(entity, script_type).expect("the storage is still there");
            assert_eq!(entry.attachment_identity(), attachment_identity);
            entry.slot().gc_handle
        };
        DETACHED.with_borrow_mut(|detached| {
            if detached.is_empty() {
                CONTROLS_BEFORE_HOOKS.replace(CONTROLS.lock().unwrap().clone());
            }
            detached.push((entity, script_type.value(), handle));
        });
        assert!(!HOOK_FAILS.replace(false), "the hook fails");
    });
    DETACHED.take();
    test_world(CallbackMask(CallbackMask::CB_AWAKE))
}

#[test]
fn a_failed_attach_runs_the_detach_hook_once_for_each_script_after_the_callbacks() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut world = hooked_world();
    let entity = world.spawn();
    AWAKE_QUEUES_FAILURE.set(true);
    HOOK_FAILS.set(true);

    let failed = catch_unwind(AssertUnwindSafe(|| {
        attach_script_requests(
            &mut world,
            &[request(entity, TYPE_A, 501), request(entity, TYPE_B, 502)],
            AttachPanicCleanup::ReleaseManaged,
        )
    }))
    .expect_err("what the callbacks queued fails");

    assert_eq!(failed.downcast_ref::<&str>(), Some(&"a queued command fails"));
    assert_eq!(DETACHED.take(), [(entity, TYPE_B, 502), (entity, TYPE_A, 501)]);
    assert_eq!(
        CONTROLS_BEFORE_HOOKS.take().last(),
        Some(&ScriptDispatchControl::Destroy)
    );
    assert_eq!(world.resource::<ManagedScriptStore>().len(), 0);
}

#[test]
fn an_attach_that_poisons_the_host_runs_the_detach_hook_without_a_call_to_it() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut world = hooked_world();
    let entity = world.spawn();
    FAIL_AWAKE.store(true, Ordering::Release);

    acacia_scripting_core::ffi::world_ptr::enter_world(&mut world, |scope| {
        catch_unwind(AssertUnwindSafe(|| {
            scope.with_mut(|world| {
                attach_script_requests(
                    world,
                    &[request(entity, TYPE_A, 501)],
                    AttachPanicCleanup::ReleaseManaged,
                )
            })
        }))
        .expect_err("the host fails");
    })
    .expect("no world is bound");

    assert_eq!(DETACHED.take(), [(entity, TYPE_A, 501)]);
    assert_eq!(CONTROLS_BEFORE_HOOKS.take(), *CONTROLS.lock().unwrap());
    assert_eq!(world.resource::<ManagedScriptStore>().len(), 0);
}

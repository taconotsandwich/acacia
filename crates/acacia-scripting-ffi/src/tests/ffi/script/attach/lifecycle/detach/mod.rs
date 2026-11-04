use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

#[cfg(feature = "acacia-behavior")]
use acacia_behavior::{
    BehaviorGraph, BehaviorInstance, BehaviorOwner, BehaviorRuntimeSet, BehaviorVm, BtNodeKind,
};
use acacia_ecs::{Resource, World};
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::ffi::world_ptr::{enter_world, with_world};
use acacia_scripting_core::managed_dispatch::{ActiveManagedDispatchSerial, ManagedDispatchState};
use acacia_scripting_core::script_host::{CallbackMask, GCHandle, ScriptTypeId};
use acacia_scripting_core::script_packet::{
    DispatchControlRecord, Opcode, PACKET_FLAG_FATAL, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES,
    PacketHeader, PacketStatus, PacketView, ScriptDispatchControl, ScriptStorageEpoch,
};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::{
    FfiEntity, FfiScriptTypeId, ManagedScriptEntry, ManagedScriptStore, ScriptTypeMap, StatusCode,
    script_commands,
};

use super::{detach_from_bound_world, detach_from_world};
use crate::systems::index::ensure_dispatch_index;

const TYPE_ID: ScriptTypeId = ScriptTypeId(42);
const GC_HANDLE: u64 = 0xdead;
static TEST_LOCK: Mutex<()> = Mutex::new(());
static CALLBACK_WORLD_ACCESS: AtomicBool = AtomicBool::new(false);
static FAIL_TEARDOWN: AtomicBool = AtomicBool::new(false);
static DESTROY_CALLS: AtomicUsize = AtomicUsize::new(0);
static LAST_REQUEST_EPOCH: AtomicU64 = AtomicU64::new(0);
static TEST_ENTITY_BITS: AtomicU64 = AtomicU64::new(0);
static QUEUE_POST_CLEANUP_CHECK: AtomicBool = AtomicBool::new(false);

struct PostCleanupCommandApplied;

impl Resource for PostCleanupCommandApplied {}

unsafe extern "C" fn teardown_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: the detach tests install this mock only as `ScriptDispatcher::dispatch_packet`, and
    // the native dispatch paths invoke that callback with the non-null pointer and exact length of
    // their own mutably borrowed packet Vec, so the slice covers initialized, writable bytes no one
    // else touches until the callback returns; u8 needs no alignment.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let view = match PacketView::decode_request(packet) {
        Ok(view) if view.header().opcode == Opcode::DispatchControl => view,
        _ => return u32::from(PacketStatus::InvalidPacket),
    };
    if view.validate_top_level::<DispatchControlRecord>().is_err() {
        return u32::from(PacketStatus::InvalidPacket);
    }
    let request = view.header();
    let controls = match view.records::<DispatchControlRecord>(
        request.records_offset,
        request.record_count,
        "detach test controls",
    ) {
        Ok(controls) => controls,
        Err(_) => return u32::from(PacketStatus::InvalidPacket),
    };
    DESTROY_CALLS.fetch_add(
        controls
            .iter()
            .filter(|control| control.control == ScriptDispatchControl::Destroy)
            .count(),
        Ordering::AcqRel,
    );
    CALLBACK_WORLD_ACCESS.store(with_world(|_| ()).is_some(), Ordering::Release);
    LAST_REQUEST_EPOCH.store(request.storage_epoch, Ordering::Release);
    if QUEUE_POST_CLEANUP_CHECK.swap(false, Ordering::AcqRel) {
        let entity = acacia_core::Entity::from(FfiEntity(TEST_ENTITY_BITS.load(Ordering::Acquire)));
        script_commands::push_world_command(move |world| {
            assert!(
                !world
                    .resource::<ManagedScriptStore>()
                    .contains(entity, TYPE_ID)
            );
            world.insert_resource(PostCleanupCommandApplied);
        });
    }

    let fatal = FAIL_TEARDOWN.load(Ordering::Acquire);
    let status = if fatal {
        PacketStatus::FatalManaged
    } else {
        PacketStatus::Ok
    };
    let payload = fatal.then_some(b"fatal teardown".as_slice());
    let payload_length = payload.map_or(0, <[u8]>::len);
    let used_bytes = PACKET_HEADER_BYTES + payload_length;
    packet.fill(0);
    PacketHeader {
        opcode: request.opcode,
        flags: PACKET_FLAG_RESPONSE | if fatal { PACKET_FLAG_FATAL } else { 0 },
        status,
        used_bytes: used_bytes as u32,
        required_bytes: used_bytes as u32,
        record_count: 0,
        records_offset: 0,
        payload_offset: if fatal { PACKET_HEADER_BYTES as u32 } else { 0 },
        payload_length: payload_length as u32,
        request_id: request.request_id,
        transaction_id: 0,
        storage_epoch: request.storage_epoch,
    }
    .encode(packet)
    .expect("detach test response header");
    if let Some(payload) = payload {
        packet[PACKET_HEADER_BYTES..used_bytes].copy_from_slice(payload);
    }
    u32::from(status)
}

fn reset_callback(fail: bool) {
    CALLBACK_WORLD_ACCESS.store(false, Ordering::Release);
    FAIL_TEARDOWN.store(fail, Ordering::Release);
    DESTROY_CALLS.store(0, Ordering::Release);
    LAST_REQUEST_EPOCH.store(0, Ordering::Release);
    TEST_ENTITY_BITS.store(0, Ordering::Release);
    QUEUE_POST_CLEANUP_CHECK.store(false, Ordering::Release);
}

fn test_world() -> (World, acacia_core::Entity) {
    let mut world = World::new();
    let entity = world.spawn();
    let entity_bits = FfiEntity::from(entity).0;
    TEST_ENTITY_BITS.store(entity_bits, Ordering::Release);
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            entity,
            TYPE_ID,
            ManagedScriptEntry::new(
                ScriptSlot::new(GCHandle(GC_HANDLE), entity_bits, CallbackMask::ALL),
                vec![1, 2, 3],
            ),
            3,
        )
        .expect("test script storage");
    let mut types = ScriptTypeMap::new();
    types.register(
        TYPE_ID,
        "Game.DetachTest".to_owned(),
        0x42,
        CallbackMask::ALL,
    );
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(teardown_dispatch);
    world.insert_resource(store);
    world.insert_resource(types);
    world.insert_resource(dispatcher);
    world.insert_resource(ManagedDispatchState::default());
    world.insert_resource(ScriptStorageEpoch::default());
    assert!(ensure_dispatch_index(&mut world));
    (world, entity)
}

#[test]
fn bound_world_detach_releases_borrow_before_teardown_callbacks() {
    let _lock = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_callback(false);
    let (mut world, entity) = test_world();
    enter_world(&mut world, |_| {
        assert_eq!(
            detach_from_bound_world(FfiEntity::from(entity), FfiScriptTypeId(TYPE_ID.0), true,),
            StatusCode::Ok
        );
    })
    .expect("no world is bound");
    assert!(CALLBACK_WORLD_ACCESS.load(Ordering::Acquire));
    assert_eq!(DESTROY_CALLS.load(Ordering::Acquire), 1);
}

#[test]
fn managed_play_reservation_fences_bound_detach_and_authorizes_administrative_detach() {
    let _lock = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_callback(false);
    let (mut world, entity) = test_world();
    crate::systems::begin_managed_play_teardown(&mut world, &[(entity, TYPE_ID)])
        .expect("reserve managed play teardown target");
    enter_world(&mut world, |_| {
        assert_eq!(
            detach_from_bound_world(FfiEntity::from(entity), FfiScriptTypeId(TYPE_ID.0), true),
            StatusCode::ScriptNotFound
        );
    })
    .expect("no world is bound");
    assert_eq!(
        detach_from_world(
            &mut world,
            FfiEntity::from(entity),
            FfiScriptTypeId(TYPE_ID.0),
            true,
        ),
        StatusCode::Ok
    );
    crate::systems::end_managed_play_teardown(&mut world);

    assert!(
        !world
            .resource::<ManagedScriptStore>()
            .contains(entity, TYPE_ID)
    );
    assert_eq!(DESTROY_CALLS.load(Ordering::Acquire), 1);
}

#[test]
fn detach_flushes_destroy_commands_after_native_cleanup() {
    let _lock = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_callback(false);
    let (mut world, entity) = test_world();
    QUEUE_POST_CLEANUP_CHECK.store(true, Ordering::Release);

    assert_eq!(
        detach_from_world(
            &mut world,
            FfiEntity::from(entity),
            FfiScriptTypeId(TYPE_ID.0),
            true,
        ),
        StatusCode::Ok
    );

    assert!(world.get_resource::<PostCleanupCommandApplied>().is_some());
    assert_eq!(DESTROY_CALLS.load(Ordering::Acquire), 1);
}

#[test]
fn detach_inside_an_outer_deferred_scope_leaves_the_flush_to_the_scope_owner() {
    let _lock = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_callback(false);
    let (mut world, entity) = test_world();
    QUEUE_POST_CLEANUP_CHECK.store(true, Ordering::Release);

    // Play-mode shutdown detaches every managed script inside one deferred scope.
    let scope = script_commands::DeferredCommandScope::enter_without_write_access(&world);

    assert_eq!(
        detach_from_world(
            &mut world,
            FfiEntity::from(entity),
            FfiScriptTypeId(TYPE_ID.0),
            true,
        ),
        StatusCode::Ok
    );
    assert!(
        world.get_resource::<PostCleanupCommandApplied>().is_none(),
        "detach drained the command buffer while an outer deferred scope was live"
    );

    // The owner's commit is where a drain underneath it is caught.
    scope.commit();

    // The commands were deferred, not dropped.
    script_commands::flush_core_commands(&mut world);
    assert!(world.get_resource::<PostCleanupCommandApplied>().is_some());
    assert_eq!(DESTROY_CALLS.load(Ordering::Acquire), 1);
}

#[test]
fn fatal_teardown_cleans_store_index_and_owner_once_before_resuming() {
    let _lock = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_callback(true);
    let (mut world, entity) = test_world();
    QUEUE_POST_CLEANUP_CHECK.store(true, Ordering::Release);
    enter_world(&mut world, |_| {
        let result = catch_unwind(AssertUnwindSafe(|| {
            detach_from_bound_world(FfiEntity::from(entity), FfiScriptTypeId(TYPE_ID.0), true)
        }));
        assert!(result.is_err());
    })
    .expect("no world is bound");

    assert!(
        !world
            .resource::<ManagedScriptStore>()
            .contains(entity, TYPE_ID)
    );
    assert_eq!(
        crate::systems::indexed_handles_for_entity(&world, entity, false),
        Some(Vec::new())
    );
    assert!(
        world.resource::<ScriptStorageEpoch>().get() > LAST_REQUEST_EPOCH.load(Ordering::Acquire)
    );
    assert_eq!(DESTROY_CALLS.load(Ordering::Acquire), 1);
    assert!(world.get_resource::<PostCleanupCommandApplied>().is_none());

    FAIL_TEARDOWN.store(false, Ordering::Release);
    enter_world(&mut world, |_| {
        assert_eq!(
            detach_from_bound_world(FfiEntity::from(entity), FfiScriptTypeId(TYPE_ID.0), true,),
            StatusCode::ScriptNotFound
        );
    })
    .expect("no world is bound");
    assert_eq!(DESTROY_CALLS.load(Ordering::Acquire), 1);
}

#[test]
fn reload_detach_preserves_neutralized_native_fields() {
    let _lock = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_callback(false);
    let (mut world, entity) = test_world();

    assert_eq!(
        detach_from_world(
            &mut world,
            FfiEntity::from(entity),
            FfiScriptTypeId(TYPE_ID.0),
            false,
        ),
        StatusCode::Ok
    );

    let store = world.resource::<ManagedScriptStore>();
    let stored = store
        .get(entity, TYPE_ID)
        .expect("reload detach keeps native storage");
    assert_eq!(stored.slot().gc_handle, 0);
    assert_eq!(stored.fixed_fields(), [1, 2, 3]);
    assert_eq!(
        crate::systems::indexed_handles_for_entity(&world, entity, false),
        Some(Vec::new())
    );
}

#[cfg(feature = "acacia-behavior")]
#[test]
fn detach_removes_only_runtimes_owned_by_the_live_attachment() {
    let _lock = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_callback(false);
    let (mut world, entity) = test_world();
    let attachment_identity = world
        .resource::<ManagedScriptStore>()
        .get(entity, TYPE_ID)
        .expect("live test script")
        .attachment_identity();
    let owner = BehaviorOwner::new(entity, TYPE_ID.0, attachment_identity);
    let survivor_owner = BehaviorOwner::new(entity, TYPE_ID.0, attachment_identity + 1);
    world.register_clonable_component::<BehaviorRuntimeSet>("BehaviorRuntimeSet");
    let vm = detach_behavior_vm();
    let mut runtimes = BehaviorRuntimeSet::default();
    let removed = runtimes.insert(BehaviorInstance::new(owner, vm.clone()));
    let survivor = runtimes.insert(BehaviorInstance::new(survivor_owner, vm));
    world.add_component(entity, runtimes);

    assert_eq!(
        detach_from_world(
            &mut world,
            FfiEntity::from(entity),
            FfiScriptTypeId(TYPE_ID.0),
            true,
        ),
        StatusCode::Ok
    );

    let runtimes = world
        .get_component::<BehaviorRuntimeSet>(entity)
        .expect("unrelated behavior owner survives detach");
    assert!(runtimes.get(removed).is_none());
    assert!(runtimes.get(survivor).is_some());
}

#[test]
fn active_dispatch_hides_retiring_attachment_until_deferred_detach_completes() {
    let _lock = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_callback(false);
    let (mut world, entity) = test_world();
    world.insert_resource(
        ActiveManagedDispatchSerial::new(7).expect("test dispatch serial is nonzero"),
    );

    assert_eq!(
        detach_from_world(
            &mut world,
            FfiEntity::from(entity),
            FfiScriptTypeId(TYPE_ID.0),
            true,
        ),
        StatusCode::Ok
    );
    assert_eq!(world.resource::<ActiveManagedDispatchSerial>().get(), 7);
    assert_eq!(
        world
            .resource::<ManagedScriptStore>()
            .get(entity, TYPE_ID)
            .expect("deferred detach keeps script until the active callback completes")
            .slot()
            .gc_handle,
        GC_HANDLE
    );
    assert_eq!(
        crate::systems::indexed_handles_for_entity(&world, entity, false),
        Some(Vec::new())
    );
    assert_eq!(DESTROY_CALLS.load(Ordering::Acquire), 0);

    world.remove_resource::<ActiveManagedDispatchSerial>();
    acacia_scripting_core::managed_dispatch::flush_deferred_controls(&mut world);

    assert!(
        !world
            .resource::<ManagedScriptStore>()
            .contains(entity, TYPE_ID)
    );
    assert_eq!(DESTROY_CALLS.load(Ordering::Acquire), 1);
}

#[cfg(feature = "acacia-behavior")]
fn detach_behavior_vm() -> BehaviorVm {
    BehaviorVm::new(
        BehaviorGraph::from_runtime_bytes(&detach_behavior_graph())
            .expect("compile detach behavior graph"),
    )
}

#[cfg(feature = "acacia-behavior")]
fn detach_behavior_graph() -> Vec<u8> {
    let mut bytes = b"ACBG".to_vec();
    bytes.extend_from_slice(&2_u16.to_le_bytes());
    bytes.extend_from_slice(&0_u16.to_le_bytes());
    bytes.push(0);
    push_behavior_string(&mut bytes, "Root");
    bytes.extend_from_slice(&1_u32.to_le_bytes());
    push_behavior_string(&mut bytes, "Root");
    bytes.push(1);
    bytes.push(BtNodeKind::Wait as u8);
    bytes.push(0);
    bytes.push(0);
    bytes.push(0);
    bytes.extend_from_slice(&(-1_i32).to_le_bytes());
    bytes.extend_from_slice(&0_f32.to_le_bytes());
    bytes.push(0);
    bytes.extend_from_slice(&0_u32.to_le_bytes());
    bytes
}

#[cfg(feature = "acacia-behavior")]
fn push_behavior_string(bytes: &mut Vec<u8>, value: &str) {
    bytes.extend_from_slice(&(value.len() as u32).to_le_bytes());
    bytes.extend_from_slice(value.as_bytes());
}

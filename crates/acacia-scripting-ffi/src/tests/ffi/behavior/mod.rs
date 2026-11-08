use acacia_behavior::{
    ActiveDelayTimer, BehaviorGraph, BehaviorInstance, BehaviorOwner, BehaviorRuntimeSet,
    BehaviorSnapshot, BehaviorVm, BtNodeKind, BtNodeStatus, LayerStatus, LeafKind, VmYield,
};
use acacia_ecs::World;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{
    CallbackMask, FfiBehaviorState, FfiBehaviorYield, FfiEntity, GCHandle, ManagedScriptEntry,
    ManagedScriptStore, ScriptSlot, ScriptTypeId, StatusCode,
};

use super::access::remove_owner_instances;
use super::snapshot::encode_snapshot;
use super::wire::encode_yield;
use super::{
    acacia_behavior_create, acacia_behavior_destroy, acacia_behavior_get_state,
    acacia_behavior_resume_condition, acacia_behavior_snapshot_copy, acacia_behavior_snapshot_len,
    acacia_behavior_tick,
};

#[test]
fn leaf_yield_conversion_preserves_wire_fields() {
    let mut vm = condition_vm();
    let yielded = vm.begin_tick(0.0).expect("begin condition tick");
    let wire = encode_yield(&vm, yielded).expect("encode leaf yield");

    assert_eq!(wire.graph_revision, 1);
    assert_eq!(wire.kind, 0);
    assert_eq!(wire.leaf_index, 0);
    assert_eq!(wire.leaf_kind, LeafKind::Condition as u8);
    assert_eq!(wire.just_entered, 0);
    assert_eq!(wire.from_state, -1);
    assert_eq!(wire.reserved0, 0);
    assert_eq!(wire.reserved1, 0);
    assert_eq!(wire.reserved2, 0);
    assert!(matches!(vm.cancel_operation(), Ok(())));
}

#[test]
fn abort_yield_uses_the_compiled_leaf_kind() {
    let vm = condition_vm();
    let wire = encode_yield(&vm, VmYield::LeafAborted(0)).expect("encode abort yield");

    assert_eq!(wire.graph_revision, 1);
    assert_eq!(wire.kind, 2);
    assert_eq!(wire.leaf_index, 0);
    assert_eq!(wire.leaf_kind, LeafKind::Condition as u8);
    assert_eq!(wire.just_entered, 0);
    assert_eq!(
        encode_yield(&vm, VmYield::LeafAborted(1)),
        Err(StatusCode::InternalError)
    );
}

#[test]
fn snapshot_encoding_matches_acbs_v1_layout() {
    let snapshot = BehaviorSnapshot::new(
        Some("Idle".to_owned()),
        None,
        LayerStatus::Failure,
        vec!["Root:Idle".to_owned()],
        vec![BtNodeStatus::new(
            "0".to_owned(),
            BtNodeKind::Task,
            LayerStatus::Success,
        )],
        vec![ActiveDelayTimer::new(
            "Root".to_owned(),
            "*".to_owned(),
            "Idle".to_owned(),
            0.25,
            1.0,
        )],
    );

    let encoded = encode_snapshot(7, &snapshot).expect("encode snapshot");
    let mut expected = b"ACBS".to_vec();
    expected.extend_from_slice(&1_u16.to_le_bytes());
    expected.extend_from_slice(&0_u16.to_le_bytes());
    expected.extend_from_slice(&7_u64.to_le_bytes());
    expected.push(1);
    push_expected_string(&mut expected, "Idle");
    expected.push(0);
    expected.push(LayerStatus::Failure as u8);
    expected.extend_from_slice(&1_u32.to_le_bytes());
    push_expected_string(&mut expected, "Root:Idle");
    expected.extend_from_slice(&1_u32.to_le_bytes());
    push_expected_string(&mut expected, "0");
    expected.push(BtNodeKind::Task as u8);
    expected.push(LayerStatus::Success as u8);
    expected.extend_from_slice(&1_u32.to_le_bytes());
    push_expected_string(&mut expected, "Root");
    push_expected_string(&mut expected, "*");
    push_expected_string(&mut expected, "Idle");
    expected.extend_from_slice(&0.25_f32.to_le_bytes());
    expected.extend_from_slice(&1.0_f32.to_le_bytes());

    assert_eq!(encoded, expected);
}

#[test]
fn owner_cleanup_removes_exact_instances_and_empty_component() {
    let mut world = World::new();
    world.register_clonable_component::<BehaviorRuntimeSet>("BehaviorRuntimeSet");
    let entity = world.spawn();
    let first_owner = BehaviorOwner::new(entity, 10, 20);
    let second_owner = BehaviorOwner::new(entity, 10, 21);
    let mut set = BehaviorRuntimeSet::default();
    set.insert(BehaviorInstance::new(first_owner, condition_vm()));
    set.insert(BehaviorInstance::new(second_owner, condition_vm()));
    world.add_component(entity, set);

    assert_eq!(remove_owner_instances(&mut world, first_owner), 1);
    let survivors = world
        .get_component::<BehaviorRuntimeSet>(entity)
        .expect("surviving owner keeps component");
    assert_eq!(survivors.len(), 1);
    drop(survivors);

    assert_eq!(remove_owner_instances(&mut world, second_owner), 1);
    assert!(world.get_component::<BehaviorRuntimeSet>(entity).is_none());
}

#[test]
fn native_abi_lifecycle_executes_against_live_ecs_owner() {
    let mut world = World::new();
    world.register_clonable_component::<BehaviorRuntimeSet>("BehaviorRuntimeSet");
    let entity = world.spawn();
    let ffi_entity = FfiEntity::from(entity);
    let script_type_id = ScriptTypeId(41);
    let slot = ScriptSlot::new(GCHandle(73), ffi_entity.0, CallbackMask::ALL);
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot, Vec::new()),
            0,
        )
        .expect("insert live script attachment");
    let attachment_identity = store
        .get(entity, script_type_id)
        .expect("inserted script attachment")
        .attachment_identity();
    world.insert_resource(store);

    enter_world(&mut world, |_| {
        let graph = condition_graph();
        let mut handle = 0;
        assert_eq!(
            unsafe {
                acacia_behavior_create(
                    ffi_entity,
                    script_type_id.0,
                    attachment_identity,
                    graph.as_ptr(),
                    graph.len() as i32,
                    &mut handle,
                )
            },
            StatusCode::Ok
        );
        assert_ne!(handle, 0);

        let mut yielded = std::mem::MaybeUninit::<FfiBehaviorYield>::uninit();
        assert_eq!(
            unsafe {
                acacia_behavior_tick(
                    ffi_entity,
                    script_type_id.0,
                    attachment_identity,
                    handle,
                    0.0,
                    yielded.as_mut_ptr(),
                )
            },
            StatusCode::Ok
        );
        let yielded = unsafe { yielded.assume_init() };
        assert_eq!(yielded.kind, 0);
        assert_eq!(yielded.leaf_index, 0);
        assert_eq!(yielded.leaf_kind, LeafKind::Condition as u8);

        let mut completed = std::mem::MaybeUninit::<FfiBehaviorYield>::uninit();
        assert_eq!(
            unsafe {
                acacia_behavior_resume_condition(
                    ffi_entity,
                    script_type_id.0,
                    attachment_identity,
                    handle,
                    1,
                    completed.as_mut_ptr(),
                )
            },
            StatusCode::Ok
        );
        let completed = unsafe { completed.assume_init() };
        assert_eq!(completed.kind, 3);
        assert_eq!(completed.status, LayerStatus::Success as u8);

        let mut state = std::mem::MaybeUninit::<FfiBehaviorState>::uninit();
        assert_eq!(
            unsafe {
                acacia_behavior_get_state(
                    ffi_entity,
                    script_type_id.0,
                    attachment_identity,
                    handle,
                    state.as_mut_ptr(),
                )
            },
            StatusCode::Ok
        );
        let state = unsafe { state.assume_init() };
        assert_eq!(state.graph_revision, 1);
        assert_eq!(state.status, LayerStatus::Success as u8);

        let mut snapshot_len = 0;
        assert_eq!(
            unsafe {
                acacia_behavior_snapshot_len(
                    ffi_entity,
                    script_type_id.0,
                    attachment_identity,
                    handle,
                    &mut snapshot_len,
                )
            },
            StatusCode::Ok
        );
        let mut snapshot = vec![0; snapshot_len as usize];
        let mut written = 0;
        assert_eq!(
            unsafe {
                acacia_behavior_snapshot_copy(
                    ffi_entity,
                    script_type_id.0,
                    attachment_identity,
                    handle,
                    snapshot.as_mut_ptr(),
                    snapshot_len,
                    &mut written,
                )
            },
            StatusCode::Ok
        );
        assert_eq!(written, snapshot_len);
        assert_eq!(&snapshot[..4], b"ACBS");

        assert_eq!(
            acacia_behavior_destroy(ffi_entity, script_type_id.0, attachment_identity, handle),
            StatusCode::Ok
        );
        let mut stale_state = std::mem::MaybeUninit::<FfiBehaviorState>::uninit();
        assert_eq!(
            unsafe {
                acacia_behavior_get_state(
                    ffi_entity,
                    script_type_id.0,
                    attachment_identity,
                    handle,
                    stale_state.as_mut_ptr(),
                )
            },
            StatusCode::InvalidHandle
        );
    })
    .expect("no world is bound");
    assert!(world.get_component::<BehaviorRuntimeSet>(entity).is_none());
}

fn condition_vm() -> BehaviorVm {
    BehaviorVm::new(
        BehaviorGraph::from_runtime_bytes(&condition_graph()).expect("compile condition graph"),
    )
}

fn condition_graph() -> Vec<u8> {
    let mut bytes = b"ACBG".to_vec();
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&0_u16.to_le_bytes());
    bytes.push(0);
    push_expected_string(&mut bytes, "Root");
    bytes.extend_from_slice(&1_u32.to_le_bytes());
    push_expected_string(&mut bytes, "Root");
    bytes.push(1);
    bytes.push(BtNodeKind::Condition as u8);
    bytes.push(1);
    push_expected_string(&mut bytes, "Ready");
    bytes.push(0);
    bytes.push(0);
    bytes.extend_from_slice(&(-1_i32).to_le_bytes());
    bytes.extend_from_slice(&0_f32.to_le_bytes());
    bytes.extend_from_slice(&0_u32.to_le_bytes());
    bytes
}

fn push_expected_string(bytes: &mut Vec<u8>, value: &str) {
    bytes.extend_from_slice(&(value.len() as u32).to_le_bytes());
    bytes.extend_from_slice(value.as_bytes());
}

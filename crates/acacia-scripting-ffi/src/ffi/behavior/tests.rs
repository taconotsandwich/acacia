use acacia_behavior::{
    ActiveDelayTimer, BehaviorGraph, BehaviorInstance, BehaviorOwner, BehaviorRuntimeSet,
    BehaviorSnapshot, BehaviorVm, BtNodeKind, BtNodeStatus, LayerStatus, LeafKind, VmYield,
};
use acacia_ecs::World;
use acacia_scripting_core::StatusCode;

use super::access::remove_owner_instances;
use super::snapshot::encode_snapshot;
use super::wire::encode_yield;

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

    assert_eq!(remove_owner_instances(&mut world, second_owner), 1);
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

mod clock;
mod driver;
mod feedback;
mod inspect;
mod lifecycle;
mod parallel_completion;
mod parallel_regions;

use crate::{
    AbortPolicy, BehaviorGraph, BehaviorVm, BtNodeKind, ExitCause, LayerStatus, LeafKind, LeafResult, ParallelPolicy,
    VmYield,
};

#[test]
fn coordinator_runs_nested_regions_and_preserves_event_order() {
    let mut vm = vm();
    initialize(&mut vm);

    let work = vm.begin_tick(0.25).expect("second tick");
    assert_leaf(work, 1, LeafKind::Task, true);
    let exited = vm
        .submit(LeafResult::Task(LayerStatus::Success))
        .expect("complete Work");
    assert_exit(exited, 1, LayerStatus::Success, ExitCause::Completed);
    let check = vm.continue_event().expect("deliver Work exit");
    assert_leaf(check, 2, LeafKind::Condition, false);
    let finish = vm.submit(LeafResult::Condition(true)).expect("complete nested Run");
    assert_leaf(finish, 0, LeafKind::Condition, false);
    assert_eq!(
        vm.submit(LeafResult::Condition(false)).expect("stay Idle"),
        VmYield::Complete(LayerStatus::Running)
    );

    let snapshot = vm.capture_snapshot();
    assert_eq!(snapshot.current_state(), Some("Idle"));
    assert_eq!(vm.previous_state(), None);
    assert!(snapshot.active_delays().is_empty());
    assert_eq!(snapshot.active_path(), ["Root:Idle", "Tree:bt"]);
    assert_eq!(
        snapshot
            .node_statuses()
            .iter()
            .map(|node| (node.path(), node.status()))
            .collect::<Vec<_>>(),
        vec![
            ("0", LayerStatus::Success),
            ("0/0", LayerStatus::Success),
            ("0/1", LayerStatus::Success),
        ]
    );

    let work = vm.begin_tick(0.25).expect("third tick");
    assert_leaf(work, 1, LeafKind::Task, true);
    let finish = vm.submit(LeafResult::Task(LayerStatus::Running)).expect("running Work");
    assert_leaf(finish, 0, LeafKind::Condition, false);
    assert_exit(
        vm.submit(LeafResult::Condition(true)).expect("request Work abort"),
        1,
        LayerStatus::Running,
        ExitCause::Preempted,
    );
    let changed = vm.continue_event().expect("deliver Work abort");
    let VmYield::StateChanged(changed) = changed else {
        panic!("expected Done state change");
    };
    assert_eq!(changed.region.value(), 0);
    assert_eq!(changed.from.map(|state| state.value()), Some(0));
    assert_eq!(changed.to.value(), 1);
    assert!(!changed.forced);
    assert_eq!(
        vm.continue_event().expect("deliver state change"),
        VmYield::Complete(LayerStatus::Success)
    );
    assert_eq!(vm.status(), LayerStatus::Success);
    assert_eq!(vm.previous_state().map(|state| state.value()), Some(0));
}

#[test]
fn state_change_snapshot_exposes_its_fields() {
    let change = crate::StateChange::new(
        "Combat".to_string(),
        Some("Idle".to_string()),
        "Attack".to_string(),
        2,
        true,
    );
    assert_eq!(change.region(), "Combat");
    assert_eq!(change.from_state(), Some("Idle"));
    assert_eq!(change.to_state(), "Attack");
    assert_eq!(change.priority(), 2);
    assert!(change.forced());
}

#[test]
fn cancelled_leaf_resumes_as_the_same_activation_on_a_later_tick() {
    let mut vm = vm();
    initialize(&mut vm);

    let first = vm.begin_tick(0.1).expect("first Work request");
    assert_leaf(first, 1, LeafKind::Task, true);
    vm.cancel_operation().expect("cancel suspended tick");

    let resumed = vm.begin_tick(0.1).expect("later Work request");
    assert_leaf(resumed, 1, LeafKind::Task, false);
    vm.cancel_operation().expect("cancel test cleanup");
}

#[test]
fn swap_revision_changes_exactly_when_the_new_graph_becomes_active() {
    let mut vm = vm();
    initialize(&mut vm);
    assert_eq!(vm.graph_revision(), 1);

    let changed = vm.begin_swap(graph(), true).expect("preserving graph swap");
    assert_eq!(vm.graph_revision(), 2);
    let VmYield::StateChanged(changed) = changed else {
        panic!("preserved state should be entered through a forced event");
    };
    assert_eq!(changed.from, None);
    assert_eq!(changed.to.value(), 0);
    assert!(changed.forced);
    assert_eq!(
        vm.continue_event().expect("complete preserved entry"),
        VmYield::Complete(LayerStatus::Running)
    );
    assert_eq!(vm.current_state().map(|state| state.value()), Some(0));

    assert_eq!(
        vm.begin_swap(graph(), false).expect("fresh graph swap"),
        VmYield::Complete(LayerStatus::Running)
    );
    assert_eq!(vm.graph_revision(), 3);
    assert_eq!(vm.current_state(), None);
}

fn initialize(vm: &mut BehaviorVm) {
    let first = vm.begin_tick(0.0).expect("initial tick");
    let VmYield::StateChanged(changed) = first else {
        panic!("first tick should enter Idle");
    };
    assert_eq!(changed.region.value(), 0);
    assert_eq!(changed.from, None);
    assert_eq!(changed.to.value(), 0);
    assert_eq!(
        vm.continue_event().expect("deliver initial state"),
        VmYield::Complete(LayerStatus::Running)
    );
}

fn assert_leaf(value: VmYield, index: u32, kind: LeafKind, just_entered: bool) {
    let VmYield::Leaf(request) = value else {
        panic!("expected leaf request, received {value:?}");
    };
    assert_eq!(request.index, index);
    assert_eq!(request.kind, kind);
    assert_eq!(request.just_entered, just_entered);
}

fn assert_exit(value: VmYield, index: u32, status: LayerStatus, cause: ExitCause) {
    let VmYield::TaskExited(exit) = value else {
        panic!("expected task exit, received {value:?}");
    };
    assert_eq!(exit.index, index);
    assert_eq!(exit.status, status);
    assert_eq!(exit.cause, cause);
}

fn vm() -> BehaviorVm {
    BehaviorVm::new(graph())
}

fn graph() -> BehaviorGraph {
    BehaviorGraph::from_runtime_bytes(&graph_bytes()).expect("compiled VM test graph")
}

fn graph_bytes() -> Vec<u8> {
    let mut bytes = header("Root", 3);
    write_string(&mut bytes, "Root");
    bytes.push(0);
    write_optional_string(&mut bytes, Some("Idle"));
    write_u32(&mut bytes, 2);
    write_state(&mut bytes, "Idle", Some("Tree"), None);
    write_state(&mut bytes, "Done", None, Some(LayerStatus::Success));
    write_u32(&mut bytes, 1);
    write_string(&mut bytes, "Idle");
    write_string(&mut bytes, "Done");
    write_i32(&mut bytes, 0);
    write_f32(&mut bytes, 0.0);
    write_optional_string(&mut bytes, Some("Finish"));
    write_optional_string(&mut bytes, None);
    write_optional_status(&mut bytes, None);

    write_string(&mut bytes, "Tree");
    bytes.push(1);
    write_node(&mut bytes, BtNodeKind::Sequence, None, 2);
    write_node(&mut bytes, BtNodeKind::Task, Some("Work"), 0);
    write_node(&mut bytes, BtNodeKind::Run, Some("Sub"), 0);

    write_string(&mut bytes, "Sub");
    bytes.push(1);
    write_node(&mut bytes, BtNodeKind::Condition, Some("Check"), 0);
    bytes
}

fn header(root: &str, regions: u32) -> Vec<u8> {
    let mut bytes = b"ACBG".to_vec();
    bytes.extend_from_slice(&crate::BEHAVIOR_GRAPH_VERSION.to_le_bytes());
    bytes.extend_from_slice(&0_u16.to_le_bytes());
    bytes.push(0);
    write_string(&mut bytes, root);
    write_u32(&mut bytes, regions);
    bytes
}

fn write_state(bytes: &mut Vec<u8>, name: &str, body: Option<&str>, terminal: Option<LayerStatus>) {
    write_string(bytes, name);
    write_u32(bytes, 0);
    write_u32(bytes, 0);
    write_u32(bytes, 0);
    write_optional_string(bytes, body);
    write_optional_status(bytes, terminal);
}

fn write_node(bytes: &mut Vec<u8>, kind: BtNodeKind, reference: Option<&str>, children: u32) {
    bytes.push(kind as u8);
    write_optional_string(bytes, reference);
    bytes.push(ParallelPolicy::RequireOne as u8);
    bytes.push(AbortPolicy::None as u8);
    write_i32(bytes, -1);
    write_f32(bytes, 0.0);
    bytes.push(0);
    write_u32(bytes, children);
}

fn write_optional_status(bytes: &mut Vec<u8>, status: Option<LayerStatus>) {
    if let Some(status) = status {
        bytes.push(1);
        bytes.push(status as u8);
    } else {
        bytes.push(0);
    }
}

fn write_optional_string(bytes: &mut Vec<u8>, value: Option<&str>) {
    if let Some(value) = value {
        bytes.push(1);
        write_string(bytes, value);
    } else {
        bytes.push(0);
    }
}

fn write_string(bytes: &mut Vec<u8>, value: &str) {
    write_u32(bytes, value.len() as u32);
    bytes.extend_from_slice(value.as_bytes());
}

fn write_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn write_i32(bytes: &mut Vec<u8>, value: i32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn write_f32(bytes: &mut Vec<u8>, value: f32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

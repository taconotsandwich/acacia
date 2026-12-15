use std::collections::BTreeMap;

use acacia_core::AssetId;
use acacia_graph::{GraphAssetValue, GraphValue};

use crate::graph::binary::{self, RawBtNode, RawRegionBody};
use crate::{AbortPolicy, BtNodeKind, LayerStatus, ParallelPolicy, RootCompletion};

use super::super::BehaviorGraphDescriptorKeys as Keys;
use super::super::encode::{ConfigValue, encode_config};
use super::{
    Author, STRIKE, assert_on_edge, assert_on_node, assert_on_one_of, choice, compile, compile_with, errors, field,
    runtime_bytes, text,
};

fn tree_root(document: &acacia_graph::GraphDocument, region: &str) -> RawBtNode {
    let raw = binary::read(&runtime_bytes(&compile(document))).expect("the runtime reads it");
    let region = raw
        .regions
        .into_iter()
        .find(|candidate| candidate.name == region)
        .expect("the region");
    let RawRegionBody::BehaviorTree(root) = region.body else {
        panic!("a behavior tree");
    };
    root
}

fn typed_task() -> (Author, acacia_graph::NodeId) {
    let mut author = Author::new();
    let root = author.root();
    let tree = author.named(Keys::NODE_BT, root, "Tree");
    let task = author.add(STRIKE, Some(tree));
    (author, task)
}

fn asset(id: AssetId) -> GraphValue {
    GraphValue::Asset(GraphAssetValue {
        asset: id,
        expected: None,
    })
}

#[test]
fn a_typed_task_writes_its_config_in_the_runtime_format() {
    let (mut author, task) = typed_task();
    let graph = AssetId::new();
    author.set(task, &field("Slot"), GraphValue::U64(7));
    author.set(task, &field("Speed"), GraphValue::F64(2.5));
    author.set(task, &field("Label"), text("hit"));
    author.set(task, &field("Graph"), asset(graph));
    author.set(task, &field("Active"), GraphValue::Bool(true));
    author.set(task, &field("Count"), GraphValue::I64(-3));
    author.set(task, &field("Mode"), choice("acacia.behavior.task_enum.Game.Mode.Fast"));

    let (output, _) = compile_with(&author.document, &[graph]);
    let raw = binary::read(&runtime_bytes(&output.expect("it compiles"))).expect("it reads");

    let RawRegionBody::BehaviorTree(root) = &raw.regions[0].body else {
        panic!("a behavior tree");
    };
    assert_eq!(root.kind, BtNodeKind::Task);
    assert_eq!(root.leaf_name.as_deref(), Some("game.strike"));
    let mut expected = 7u32.to_le_bytes().to_vec();
    let name = |out: &mut Vec<u8>, name: &str, kind: u8| {
        out.extend_from_slice(&(name.len() as u32).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.push(kind);
    };
    name(&mut expected, "Active", 1);
    expected.push(1);
    name(&mut expected, "Count", 2);
    expected.extend_from_slice(&(-3i32).to_le_bytes());
    name(&mut expected, "Graph", 6);
    expected.extend_from_slice(graph.value().as_bytes());
    name(&mut expected, "Label", 4);
    expected.extend_from_slice(&3u32.to_le_bytes());
    expected.extend_from_slice(b"hit");
    name(&mut expected, "Mode", 5);
    expected.extend_from_slice(&4u32.to_le_bytes());
    expected.extend_from_slice(b"Fast");
    name(&mut expected, "Slot", 7);
    expected.extend_from_slice(&7u32.to_le_bytes());
    name(&mut expected, "Speed", 3);
    expected.extend_from_slice(&2.5f32.to_le_bytes());
    assert_eq!(root.config.as_deref(), Some(expected.as_slice()));
}

#[test]
fn a_typed_task_with_no_values_still_carries_a_config_and_a_method_task_has_none() {
    let (mut author, task) = typed_task();
    author.node_mut(task).properties.clear();
    let typed = tree_root(&author.document, "Tree");
    assert_eq!(typed.config, Some(encode_config(&BTreeMap::new())));

    let mut author = Author::new();
    let root = author.root();
    let tree = author.named(Keys::NODE_BT, root, "Tree");
    author.leaf(Keys::NODE_TASK, tree, "Patrol");
    let method = tree_root(&author.document, "Tree");
    assert_eq!(method.kind, BtNodeKind::Task);
    assert_eq!(method.leaf_name.as_deref(), Some("Patrol"));
    assert_eq!(method.config, None);
}

#[test]
fn encoded_config_keeps_the_ascending_order_the_decoder_requires() {
    let fields = BTreeMap::from([
        ("b".to_string(), ConfigValue::Int(1)),
        ("a".to_string(), ConfigValue::Identifier(2)),
    ]);

    let bytes = encode_config(&fields);

    assert_eq!(&bytes[..4], &2u32.to_le_bytes());
    assert_eq!(&bytes[4..9], &[1, 0, 0, 0, b'a']);
}

#[test]
fn an_asset_inside_a_config_is_a_dependency_of_the_compile() {
    let (mut author, task) = typed_task();
    let graph = AssetId::new();
    author.set(task, &field("Graph"), asset(graph));

    let (output, dependencies) = compile_with(&author.document, &[graph]);

    output.expect("it compiles");
    assert_eq!(dependencies, vec![graph]);
}

#[test]
fn an_unresolved_asset_is_located_and_a_cleared_one_is_left_out() {
    let (mut author, task) = typed_task();
    author.set(task, &field("Graph"), asset(AssetId::new()));
    assert_on_node(&errors(&author.document), "behavior.task_asset", task);

    author.node_mut(task).properties.clear();
    author.set(task, &field("Graph"), asset(AssetId::NIL));
    let (output, dependencies) = compile_with(&author.document, &[]);
    let root = {
        let raw = binary::read(&runtime_bytes(&output.expect("it compiles"))).expect("it reads");
        let RawRegionBody::BehaviorTree(root) = raw.regions.into_iter().next().unwrap().body else {
            panic!("a behavior tree");
        };
        root
    };
    assert!(dependencies.is_empty());
    assert_eq!(root.config, Some(encode_config(&BTreeMap::new())));
}

#[test]
fn a_value_the_format_cannot_carry_is_located_on_its_node() {
    for value in [
        GraphValue::U64(u64::from(u32::MAX) + 1),
        GraphValue::I64(i64::from(i32::MAX) + 1),
        GraphValue::Vec2([0.0, 0.0]),
    ] {
        let (mut author, task) = typed_task();
        author.set(task, &field("Slot"), value);
        let errors = errors(&author.document);
        assert_on_node(&errors, "behavior.task_value", task);
        let on_slot = errors
            .iter()
            .find(|error| error.code == "behavior.task_value")
            .and_then(|error| error.property.as_ref())
            .map(|property| property.key.as_str().to_string());
        assert_eq!(on_slot, Some(field("Slot")));
    }
}

#[test]
fn every_tree_kind_lowers_with_its_own_settings() {
    let mut author = Author::new();
    let root = author.root();
    let tree = author.named(Keys::NODE_BT, root, "Tree");
    let sequence = author.add(Keys::NODE_SEQUENCE, Some(tree));
    let selector = author.add(Keys::NODE_SELECTOR, Some(sequence));
    let invert = author.add(Keys::NODE_INVERT, Some(selector));
    author.node_mut(invert).order = Some(0);
    author.leaf(Keys::NODE_CONDITION, invert, "IsGrounded");
    let repeat = author.add(Keys::NODE_REPEAT, Some(selector));
    author.node_mut(repeat).order = Some(1);
    author.set(repeat, Keys::PROPERTY_COUNT, GraphValue::I64(3));
    let cooldown = author.add(Keys::NODE_COOLDOWN, Some(repeat));
    author.set(cooldown, Keys::PROPERTY_SECONDS, GraphValue::F64(0.5));
    let timeout = author.add(Keys::NODE_TIMEOUT, Some(cooldown));
    author.set(timeout, Keys::PROPERTY_SECONDS, GraphValue::F64(2.0));
    let guard = author.leaf(Keys::NODE_GUARD, timeout, "CanAct");
    author.set(guard, Keys::PROPERTY_ABORT, choice(Keys::ABORT_BOTH));
    let parallel = author.add(Keys::NODE_PARALLEL, Some(guard));
    author.set(parallel, Keys::PROPERTY_POLICY, choice(Keys::POLICY_REQUIRE_ONE));
    let wait = author.add(Keys::NODE_WAIT, Some(parallel));
    author.set(wait, Keys::PROPERTY_SECONDS, GraphValue::F64(0.25));

    let sequence = tree_root(&author.document, "Tree");

    assert_eq!(sequence.kind, BtNodeKind::Sequence);
    let selector = &sequence.children[0];
    assert_eq!(selector.kind, BtNodeKind::Selector);
    assert_eq!(selector.children[0].kind, BtNodeKind::Invert);
    assert_eq!(selector.children[0].children[0].kind, BtNodeKind::Condition);
    let repeat = &selector.children[1];
    assert_eq!((repeat.kind, repeat.repeat_count), (BtNodeKind::Repeat, 3));
    let cooldown = &repeat.children[0];
    assert_eq!((cooldown.kind, cooldown.seconds), (BtNodeKind::Cooldown, 0.5));
    let timeout = &cooldown.children[0];
    assert_eq!((timeout.kind, timeout.seconds), (BtNodeKind::Timeout, 2.0));
    let guard = &timeout.children[0];
    assert_eq!(guard.kind, BtNodeKind::Guard);
    assert_eq!(guard.leaf_name.as_deref(), Some("CanAct"));
    assert_eq!(guard.abort_policy, AbortPolicy::Both);
    let parallel = &guard.children[0];
    assert_eq!(parallel.kind, BtNodeKind::Parallel);
    assert_eq!(parallel.parallel_policy, ParallelPolicy::RequireOne);
    assert_eq!(parallel.children[0].seconds, 0.25);
}

#[test]
fn children_run_in_the_order_the_author_gave_them() {
    let mut author = Author::new();
    let root = author.root();
    let tree = author.named(Keys::NODE_BT, root, "Tree");
    let sequence = author.add(Keys::NODE_SEQUENCE, Some(tree));
    for (leaf, order) in [("Third", 2), ("First", 0), ("Second", 1)] {
        let task = author.leaf(Keys::NODE_TASK, sequence, leaf);
        author.node_mut(task).order = Some(order);
    }

    let lowered = tree_root(&author.document, "Tree");

    let names: Vec<_> = lowered
        .children
        .iter()
        .map(|child| child.leaf_name.as_deref().expect("a leaf"))
        .collect();
    assert_eq!(names, ["First", "Second", "Third"]);
}

#[test]
fn a_state_machine_lowers_its_lists_terminal_and_transitions() {
    let mut author = Author::new();
    let root = author.root();
    author.set(root, Keys::PROPERTY_TARGET_BRAIN, text("Game.Brain"));
    let fsm = author.named(Keys::NODE_FSM, root, "Main");
    let a = author.initial_state(fsm, "A");
    let list = |values: &[&str]| {
        GraphValue::List(acacia_graph::GraphListValue {
            element_type: super::key_ref(Keys::TYPE_STRING),
            values: values.iter().map(|value| text(value)).collect(),
        })
    };
    author.set(a, Keys::PROPERTY_ON_ENTER, list(&["Enter"]));
    author.set(a, Keys::PROPERTY_ON_UPDATE, list(&["Update"]));
    author.set(a, Keys::PROPERTY_ON_EXIT, list(&["Exit"]));
    let b = author.named(Keys::NODE_STATE, fsm, "B");
    author.set(b, Keys::PROPERTY_TERMINAL, choice(Keys::STATUS_SUCCESS));
    let any = author.add(Keys::NODE_ANY_STATE, Some(fsm));
    let forward = author.transition(a, b);
    author.set_edge(forward, Keys::PROPERTY_CONDITION, text("Go"));
    author.set_edge(forward, Keys::PROPERTY_GUARD, text("May"));
    author.set_edge(forward, Keys::PROPERTY_PRIORITY, GraphValue::I64(4));
    author.set_edge(forward, Keys::PROPERTY_DELAY, GraphValue::F64(0.5));
    let back = author.transition(any, a);
    author.set_edge(back, Keys::PROPERTY_CONDITION, text("Reset"));

    let raw = binary::read(&runtime_bytes(&compile(&author.document))).expect("it reads");

    assert_eq!(raw.target_brain.as_deref(), Some("Game.Brain"));
    assert_eq!(raw.root_completion, RootCompletion::Repeat);
    let RawRegionBody::Fsm(region) = &raw.regions[0].body else {
        panic!("a state machine");
    };
    assert_eq!(region.initial_state.as_deref(), Some("A"));
    let state = |name: &str| {
        region
            .states
            .iter()
            .find(|state| state.name == name)
            .expect("the state")
    };
    assert_eq!(state("A").on_enter, ["Enter"]);
    assert_eq!(state("A").on_update, ["Update"]);
    assert_eq!(state("A").on_exit, ["Exit"]);
    assert_eq!(state("A").terminal, None);
    assert_eq!(state("B").terminal, Some(LayerStatus::Success));
    let forward = &region.transitions[0];
    assert_eq!((forward.from.as_str(), forward.to.as_str()), ("A", "B"));
    assert_eq!(forward.condition.as_deref(), Some("Go"));
    assert_eq!(forward.guard.as_deref(), Some("May"));
    assert_eq!((forward.priority, forward.delay), (4, 0.5));
    assert_eq!(forward.on_status, None);
    let back = &region.transitions[1];
    assert_eq!((back.from.as_str(), back.to.as_str()), ("*", "A"));
}

#[test]
fn compile_diagnostics_carry_the_source_node() {
    let mut author = Author::new();
    let root = author.root();
    let tree = author.named(Keys::NODE_BT, root, "Tree");
    let sequence = author.add(Keys::NODE_SEQUENCE, Some(tree));
    let empty = author.add(Keys::NODE_SELECTOR, Some(sequence));
    let invert = author.add(Keys::NODE_INVERT, Some(sequence));
    author.add(Keys::NODE_WAIT, Some(invert));
    author.add(Keys::NODE_WAIT, Some(invert));
    let blank = author.add(Keys::NODE_TASK, Some(sequence));
    let run = author.add(Keys::NODE_RUN, Some(sequence));
    let run_fsm = author.add(Keys::NODE_RUN, Some(sequence));
    let unnamed = author.named(Keys::NODE_FSM, run_fsm, " ");
    let wait = author.add(Keys::NODE_WAIT, Some(sequence));
    author.set(wait, Keys::PROPERTY_SECONDS, GraphValue::F64(-1.0));
    let repeat = author.add(Keys::NODE_REPEAT, Some(sequence));
    author.set(repeat, Keys::PROPERTY_COUNT, GraphValue::I64(0));
    author.add(Keys::NODE_WAIT, Some(repeat));

    let errors = errors(&author.document);

    assert_on_node(&errors, "behavior.composite_children", empty);
    assert_on_node(&errors, "behavior.decorator_child", invert);
    assert_on_node(&errors, "behavior.blank_leaf", blank);
    assert_on_node(&errors, "behavior.run_region", run);
    assert_on_node(&errors, "behavior.blank_name", unnamed);
    assert_on_node(&errors, "behavior.seconds", wait);
    assert_on_node(&errors, "behavior.repeat_count", repeat);
}

#[test]
fn a_state_machine_needs_one_initial_state_and_unique_names() {
    let mut author = Author::new();
    let root = author.root();
    let fsm = author.named(Keys::NODE_FSM, root, "Main");
    let plain = author.named(Keys::NODE_STATE, fsm, "A");
    assert_on_node(&errors(&author.document), "behavior.initial_state", fsm);

    let first = author.initial_state(fsm, "B");
    let second = author.initial_state(fsm, "A");
    let errors = errors(&author.document);
    assert_on_one_of(&errors, "behavior.initial_state", &[first, second]);
    assert_on_one_of(&errors, "behavior.duplicate_state", &[plain, second]);
}

#[test]
fn region_names_are_unique_across_the_document() {
    let mut author = Author::new();
    let root = author.root();
    let tree = author.named(Keys::NODE_BT, root, "Same");
    let run = author.add(Keys::NODE_RUN, Some(tree));
    let nested = author.named(Keys::NODE_BT, run, "Same");
    author.add(Keys::NODE_WAIT, Some(nested));

    assert_on_node(&errors(&author.document), "behavior.duplicate_region", nested);
}

#[test]
fn a_state_named_like_any_state_is_refused() {
    let mut author = Author::new();
    let root = author.root();
    let fsm = author.named(Keys::NODE_FSM, root, "Main");
    let state = author.initial_state(fsm, "*");

    assert_on_node(&errors(&author.document), "behavior.reserved_name", state);
}

#[test]
fn a_transition_on_status_cannot_also_have_a_condition() {
    let mut author = Author::new();
    let root = author.root();
    let fsm = author.named(Keys::NODE_FSM, root, "Main");
    let a = author.initial_state(fsm, "A");
    let b = author.named(Keys::NODE_STATE, fsm, "B");
    let edge = author.transition(a, b);
    author.set_edge(edge, Keys::PROPERTY_ON_STATUS, choice(Keys::STATUS_SUCCESS));
    author.set_edge(edge, Keys::PROPERTY_CONDITION, text("Go"));

    assert_on_edge(&errors(&author.document), "behavior.transition_mixed", edge);
}

#[test]
fn a_transition_crossing_state_machines_is_reported_rather_than_dropped() {
    let mut author = Author::new();
    let root = author.root();
    let tree = author.named(Keys::NODE_BT, root, "Tree");
    let parallel = author.add(Keys::NODE_PARALLEL, Some(tree));
    let first_run = author.add(Keys::NODE_RUN, Some(parallel));
    let first = author.named(Keys::NODE_FSM, first_run, "First");
    let a = author.initial_state(first, "A");
    let second_run = author.add(Keys::NODE_RUN, Some(parallel));
    let second = author.named(Keys::NODE_FSM, second_run, "Second");
    let b = author.initial_state(second, "B");
    let edge = author.transition(a, b);

    assert_on_edge(&errors(&author.document), "behavior.transition_region", edge);
}

#[test]
fn a_node_with_no_place_in_the_runtime_is_reported_rather_than_dropped() {
    let mut author = Author::new();
    let root = author.root();
    let fsm = author.named(Keys::NODE_FSM, root, "Main");
    let state = author.initial_state(fsm, "A");
    let body = author.named(Keys::NODE_BT, state, "Body");
    let stray = author.add(Keys::NODE_SEQUENCE, Some(body));
    author.node_mut(stray).parent = Some(fsm);
    let unknown = author.add(Keys::NODE_WAIT, Some(body));
    author.node_mut(unknown).parent = Some(fsm);
    author.node_mut(unknown).kind = super::key_ref("acacia.behavior.node.retired");

    let errors = errors(&author.document);

    assert_on_node(&errors, "behavior.misplaced_node", stray);
    assert_on_node(&errors, "behavior.misplaced_node", unknown);
}

#[test]
fn a_document_needs_one_root_holding_one_region() {
    let empty = Author::new();
    assert!(
        errors(&empty.document)
            .iter()
            .any(|error| error.code == "behavior.root_missing")
    );

    let mut author = Author::new();
    let root = author.root();
    assert_on_node(&errors(&author.document), "behavior.root_region", root);

    let fsm = author.named(Keys::NODE_FSM, root, "Main");
    author.initial_state(fsm, "A");
    let extra = author.root();
    assert_on_one_of(&errors(&author.document), "behavior.root_duplicate", &[root, extra]);
}

#[test]
fn another_domain_or_version_is_refused() {
    let mut author = Author::new();
    let root = author.root();
    let fsm = author.named(Keys::NODE_FSM, root, "Main");
    author.initial_state(fsm, "A");
    let mut other = author.document.clone();
    other.domain = super::key_ref("acacia.shader");
    assert!(
        errors(&other)
            .iter()
            .any(|error| error.code == "behavior.domain_mismatch")
    );
    let mut newer = author.document.clone();
    newer.domain_version += 1;
    assert!(
        errors(&newer)
            .iter()
            .any(|error| error.code == "behavior.domain_version")
    );
}

#[test]
fn run_node_with_multiple_regions_at_root_validates_children_without_depth_error() {
    let mut author = Author::new();
    let root = author.root();
    let tree = author.named(Keys::NODE_BT, root, "Tree");
    let run = author.add(Keys::NODE_RUN, Some(tree));
    let first = author.named(Keys::NODE_BT, run, "First");
    author.add(Keys::NODE_WAIT, Some(first));
    let second = author.named(Keys::NODE_BT, run, "Second");
    author.add(Keys::NODE_WAIT, Some(second));

    let diagnostics = errors(&author.document);
    assert_on_node(&diagnostics, "behavior.run_region", run);
    assert!(
        diagnostics.iter().all(|error| error.code != "behavior.too_deep"),
        "children of root Run must lower at depth 1, got {diagnostics:#?}"
    );
}

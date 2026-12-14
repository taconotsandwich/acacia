mod source;

use crate::{AbortPolicy, BtNodeKind, LayerStatus, LeafKind, ParallelPolicy, RootCompletion};

use super::{BehaviorGraph, GraphError, RegionBody};

#[test]
fn compiles_csharp_runtime_format_and_stable_leaf_ordinals() {
    let graph = BehaviorGraph::from_runtime_bytes(&fixture()).expect("compiled graph");

    assert_eq!(graph.target_brain(), Some("Game.EnemyBrain"));
    assert_eq!(graph.region(graph.root_region()).name(), "Root");
    assert_eq!(
        graph
            .required_leaves()
            .iter()
            .map(|leaf| (leaf.name(), leaf.kind()))
            .collect::<Vec<_>>(),
        vec![
            ("Enter", LeafKind::Action),
            ("Tick", LeafKind::Action),
            ("Exit", LeafKind::Action),
            ("Ready", LeafKind::Condition),
            ("Allowed", LeafKind::Condition),
            ("Work", LeafKind::Task),
        ]
    );

    let RegionBody::Fsm(root) = graph.region(graph.root_region()).body() else {
        panic!("root region must be an FSM");
    };
    assert_eq!(root.state(root.initial_state()).name(), "Idle");
    assert_eq!(root.transitions().len(), 1);
    assert_eq!(root.transitions()[0].priority(), 5);
    assert_eq!(root.transitions()[0].delay(), 0.25);

    let tree_id = graph.region_id("Tree").expect("tree region");
    let RegionBody::BehaviorTree(tree) = graph.region(tree_id).body() else {
        panic!("Tree must be a behavior tree");
    };
    assert_eq!(tree.kind(), BtNodeKind::Sequence);
    assert_eq!(tree.children().len(), 2);
    assert_eq!(tree.children()[0].kind(), BtNodeKind::Guard);
    assert_eq!(tree.children()[0].abort_policy(), AbortPolicy::Both);
    assert_eq!(tree.children()[1].kind(), BtNodeKind::Run);
    assert_eq!(
        graph.region(tree.children()[1].region().expect("Run target")).name(),
        "Sub"
    );
}

#[test]
fn reads_the_authored_root_completion_and_rejects_unknown_values() {
    const OFFSET: usize = 6;
    let mut bytes = fixture();
    assert_eq!(
        BehaviorGraph::from_runtime_bytes(&bytes)
            .expect("repeat graph")
            .root_completion(),
        RootCompletion::Repeat
    );

    bytes[OFFSET] = RootCompletion::Finish as u8;
    assert_eq!(
        BehaviorGraph::from_runtime_bytes(&bytes)
            .expect("finish graph")
            .root_completion(),
        RootCompletion::Finish
    );

    bytes[OFFSET] = 2;
    assert!(matches!(
        BehaviorGraph::from_runtime_bytes(&bytes),
        Err(GraphError::UnknownEnum("root completion", 2))
    ));
}

#[test]
fn rejects_every_truncated_prefix_and_trailing_bytes() {
    let bytes = fixture();
    for length in 0..bytes.len() {
        assert!(
            BehaviorGraph::from_runtime_bytes(&bytes[..length]).is_err(),
            "prefix {length} unexpectedly parsed"
        );
    }

    let mut trailing = bytes;
    trailing.push(0);
    assert!(matches!(
        BehaviorGraph::from_runtime_bytes(&trailing),
        Err(GraphError::TrailingBytes)
    ));
}

#[test]
fn rejects_region_reference_cycles() {
    let mut bytes = header(None, "A", 2);
    write_bt_region(&mut bytes, "A", |bytes| write_run(bytes, "B"));
    write_bt_region(&mut bytes, "B", |bytes| write_run(bytes, "A"));

    let error = BehaviorGraph::from_runtime_bytes(&bytes).expect_err("cyclic graph");
    assert!(matches!(error, GraphError::InvalidDescriptor(message) if message.contains("cycle")));
}

fn configured_graph(first: Option<&[u8]>, second: Option<&[u8]>) -> Vec<u8> {
    let mut bytes = header(None, "Tree", 1);
    write_bt_region(&mut bytes, "Tree", |bytes| {
        write_node_header(
            bytes,
            BtNodeKind::Sequence,
            None,
            ParallelPolicy::RequireOne,
            AbortPolicy::None,
            -1,
            0.0,
            2,
        );
        for config in [first, second] {
            write_configured_node(
                bytes,
                BtNodeKind::Task,
                Some("task.id"),
                ParallelPolicy::RequireOne,
                AbortPolicy::None,
                -1,
                0.0,
                config,
                0,
            );
        }
    });
    bytes
}

#[test]
fn task_configuration_reaches_the_leaf_requirement_unread() {
    let graph =
        BehaviorGraph::from_runtime_bytes(&configured_graph(Some(b"\xFFopaque"), None)).expect("configured graph");

    let leaves = graph.required_leaves();
    assert_eq!(leaves.len(), 2);
    assert_eq!(leaves[0].name(), "task.id");
    assert_eq!(leaves[0].config(), Some(&b"\xFFopaque"[..]));
    assert_eq!(leaves[1].config(), None);
}

#[test]
fn a_task_type_has_one_ordinal_per_distinct_configuration() {
    let same = BehaviorGraph::from_runtime_bytes(&configured_graph(Some(b"a"), Some(b"a")))
        .expect("graph with one configuration");
    assert_eq!(same.required_leaves().len(), 1);

    let distinct = BehaviorGraph::from_runtime_bytes(&configured_graph(Some(b"a"), Some(b"b")))
        .expect("graph with two configurations");
    assert_eq!(distinct.required_leaves().len(), 2);
}

#[test]
fn fsm_transition_rejects_on_status_mixed_with_condition_or_guard_alone() {
    let mixed_transition = |condition: Option<&str>, guard: Option<&str>| {
        let mut bytes = header(None, "Root", 1);
        write_string(&mut bytes, "Root");
        bytes.push(0);
        write_optional_string(&mut bytes, Some("A"));
        write_u32(&mut bytes, 2);
        for name in ["A", "B"] {
            write_string(&mut bytes, name);
            write_string_list(&mut bytes, &[]);
            write_string_list(&mut bytes, &[]);
            write_string_list(&mut bytes, &[]);
            write_optional_string(&mut bytes, None);
            write_optional_status(&mut bytes, None);
        }
        write_u32(&mut bytes, 1);
        write_string(&mut bytes, "A");
        write_string(&mut bytes, "B");
        write_i32(&mut bytes, 0);
        write_f32(&mut bytes, 0.0);
        write_optional_string(&mut bytes, condition);
        write_optional_string(&mut bytes, guard);
        write_optional_status(&mut bytes, Some(LayerStatus::Success));
        bytes
    };

    for bytes in [
        mixed_transition(Some("Ready"), None),
        mixed_transition(None, Some("Allowed")),
    ] {
        let error = BehaviorGraph::from_runtime_bytes(&bytes).expect_err("mixed transition must fail");
        assert!(
            matches!(&error, GraphError::InvalidDescriptor(message) if message.contains("mixes body-status")),
            "{error}"
        );
    }
}

#[test]
fn only_task_nodes_can_carry_configuration() {
    let mut bytes = header(None, "Tree", 1);
    write_bt_region(&mut bytes, "Tree", |bytes| {
        write_configured_node(
            bytes,
            BtNodeKind::Condition,
            Some("Ready"),
            ParallelPolicy::RequireOne,
            AbortPolicy::None,
            -1,
            0.0,
            Some(b"a"),
            0,
        );
    });

    let error = BehaviorGraph::from_runtime_bytes(&bytes).expect_err("configured condition");
    assert!(
        matches!(&error, GraphError::InvalidDescriptor(message) if message.contains("configuration")),
        "{error}"
    );
}

#[test]
fn an_unsupported_format_version_is_refused() {
    const UNSUPPORTED: u16 = crate::BEHAVIOR_GRAPH_VERSION + 1;
    let mut bytes = fixture();
    bytes[4..6].copy_from_slice(&UNSUPPORTED.to_le_bytes());

    assert!(matches!(
        BehaviorGraph::from_runtime_bytes(&bytes),
        Err(GraphError::UnsupportedVersion(UNSUPPORTED))
    ));
}

#[test]
fn rejects_truncated_configuration_and_bad_presence() {
    let bytes = configured_graph(Some(b"abc"), None);
    let config_end = bytes
        .windows(3)
        .position(|window| window == b"abc")
        .expect("configuration bytes")
        + 3;
    assert!(BehaviorGraph::from_runtime_bytes(&bytes[..config_end - 1]).is_err());

    let mut bad_presence = bytes.clone();
    bad_presence[config_end - 3 - 4 - 1] = 2;
    assert!(matches!(
        BehaviorGraph::from_runtime_bytes(&bad_presence),
        Err(GraphError::InvalidPresence(2))
    ));
}

#[test]
fn repeat_node_accepts_infinite_count_and_rejects_zero() {
    let repeat_graph = |count: i32| {
        let mut bytes = header(None, "Tree", 1);
        write_bt_region(&mut bytes, "Tree", |bytes| {
            write_node_header(
                bytes,
                BtNodeKind::Repeat,
                None,
                ParallelPolicy::RequireOne,
                AbortPolicy::None,
                count,
                0.0,
                1,
            );
            write_task(bytes, "Work");
        });
        bytes
    };

    assert!(BehaviorGraph::from_runtime_bytes(&repeat_graph(-1)).is_ok());
    assert!(BehaviorGraph::from_runtime_bytes(&repeat_graph(0)).is_err());
    assert!(BehaviorGraph::from_runtime_bytes(&repeat_graph(-2)).is_err());
}

#[test]
fn same_leaf_name_keeps_distinct_kind_ordinals() {
    let mut bytes = header(None, "Root", 2);
    write_string(&mut bytes, "Root");
    bytes.push(0);
    write_optional_string(&mut bytes, Some("Idle"));
    write_u32(&mut bytes, 1);
    write_string(&mut bytes, "Idle");
    write_string_list(&mut bytes, &["Shared"]);
    write_u32(&mut bytes, 0);
    write_u32(&mut bytes, 0);
    write_optional_string(&mut bytes, None);
    write_optional_status(&mut bytes, None);
    write_u32(&mut bytes, 1);
    write_string(&mut bytes, "Idle");
    write_string(&mut bytes, "Idle");
    write_i32(&mut bytes, 0);
    write_f32(&mut bytes, 0.0);
    write_optional_string(&mut bytes, Some("Shared"));
    write_optional_string(&mut bytes, None);
    write_optional_status(&mut bytes, None);
    write_bt_region(&mut bytes, "Tree", |bytes| write_task(bytes, "Shared"));

    let graph = BehaviorGraph::from_runtime_bytes(&bytes).expect("compiled graph");
    assert_eq!(
        graph
            .required_leaves()
            .iter()
            .map(|leaf| (leaf.name(), leaf.kind()))
            .collect::<Vec<_>>(),
        vec![
            ("Shared", LeafKind::Action),
            ("Shared", LeafKind::Condition),
            ("Shared", LeafKind::Task),
        ]
    );
}

fn fixture() -> Vec<u8> {
    let mut bytes = header(Some("Game.EnemyBrain"), "Root", 3);

    write_string(&mut bytes, "Root");
    bytes.push(0);
    write_optional_string(&mut bytes, Some("Idle"));
    write_u32(&mut bytes, 2);

    write_string(&mut bytes, "Idle");
    write_string_list(&mut bytes, &["Enter"]);
    write_string_list(&mut bytes, &["Tick"]);
    write_string_list(&mut bytes, &["Exit"]);
    write_optional_string(&mut bytes, Some("Tree"));
    write_optional_status(&mut bytes, None);

    write_string(&mut bytes, "Done");
    write_u32(&mut bytes, 0);
    write_u32(&mut bytes, 0);
    write_u32(&mut bytes, 0);
    write_optional_string(&mut bytes, None);
    write_optional_status(&mut bytes, Some(LayerStatus::Success));

    write_u32(&mut bytes, 1);
    write_string(&mut bytes, "Idle");
    write_string(&mut bytes, "Done");
    write_i32(&mut bytes, 5);
    write_f32(&mut bytes, 0.25);
    write_optional_string(&mut bytes, Some("Ready"));
    write_optional_string(&mut bytes, Some("Allowed"));
    write_optional_status(&mut bytes, None);

    write_bt_region(&mut bytes, "Tree", |bytes| {
        write_node_header(
            bytes,
            BtNodeKind::Sequence,
            None,
            ParallelPolicy::RequireOne,
            AbortPolicy::None,
            -1,
            0.0,
            2,
        );
        write_node_header(
            bytes,
            BtNodeKind::Guard,
            Some("Allowed"),
            ParallelPolicy::RequireOne,
            AbortPolicy::Both,
            -1,
            0.0,
            1,
        );
        write_task(bytes, "Work");
        write_run(bytes, "Sub");
    });
    write_bt_region(&mut bytes, "Sub", |bytes| write_condition(bytes, "Ready"));
    bytes
}

fn header(target: Option<&str>, root: &str, regions: u32) -> Vec<u8> {
    let mut bytes = b"ACBG".to_vec();
    write_u16(&mut bytes, crate::BEHAVIOR_GRAPH_VERSION);
    write_u16(&mut bytes, 0);
    write_optional_string(&mut bytes, target);
    write_string(&mut bytes, root);
    write_u32(&mut bytes, regions);
    bytes
}

fn write_bt_region(bytes: &mut Vec<u8>, name: &str, root: impl FnOnce(&mut Vec<u8>)) {
    write_string(bytes, name);
    bytes.push(1);
    root(bytes);
}

fn write_task(bytes: &mut Vec<u8>, name: &str) {
    write_node_header(
        bytes,
        BtNodeKind::Task,
        Some(name),
        ParallelPolicy::RequireOne,
        AbortPolicy::None,
        -1,
        0.0,
        0,
    );
}

fn write_condition(bytes: &mut Vec<u8>, name: &str) {
    write_node_header(
        bytes,
        BtNodeKind::Condition,
        Some(name),
        ParallelPolicy::RequireOne,
        AbortPolicy::None,
        -1,
        0.0,
        0,
    );
}

fn write_run(bytes: &mut Vec<u8>, region: &str) {
    write_node_header(
        bytes,
        BtNodeKind::Run,
        Some(region),
        ParallelPolicy::RequireOne,
        AbortPolicy::None,
        -1,
        0.0,
        0,
    );
}

#[allow(clippy::too_many_arguments)]
fn write_node_header(
    bytes: &mut Vec<u8>,
    kind: BtNodeKind,
    leaf: Option<&str>,
    parallel: ParallelPolicy,
    abort: AbortPolicy,
    repeat: i32,
    seconds: f32,
    children: u32,
) {
    write_configured_node(bytes, kind, leaf, parallel, abort, repeat, seconds, None, children);
}

#[allow(clippy::too_many_arguments)]
fn write_configured_node(
    bytes: &mut Vec<u8>,
    kind: BtNodeKind,
    leaf: Option<&str>,
    parallel: ParallelPolicy,
    abort: AbortPolicy,
    repeat: i32,
    seconds: f32,
    config: Option<&[u8]>,
    children: u32,
) {
    bytes.push(kind as u8);
    write_optional_string(bytes, leaf);
    bytes.push(parallel as u8);
    bytes.push(abort as u8);
    write_i32(bytes, repeat);
    write_f32(bytes, seconds);
    if let Some(config) = config {
        bytes.push(1);
        write_u32(bytes, config.len() as u32);
        bytes.extend_from_slice(config);
    } else {
        bytes.push(0);
    }
    write_u32(bytes, children);
}

fn write_optional_status(bytes: &mut Vec<u8>, status: Option<LayerStatus>) {
    match status {
        Some(status) => {
            bytes.push(1);
            bytes.push(status as u8);
        }
        None => bytes.push(0),
    }
}

fn write_string_list(bytes: &mut Vec<u8>, values: &[&str]) {
    write_u32(bytes, values.len() as u32);
    for value in values {
        write_string(bytes, value);
    }
}

fn write_optional_string(bytes: &mut Vec<u8>, value: Option<&str>) {
    match value {
        Some(value) => {
            bytes.push(1);
            write_string(bytes, value);
        }
        None => bytes.push(0),
    }
}

fn write_string(bytes: &mut Vec<u8>, value: &str) {
    write_u32(bytes, value.len() as u32);
    bytes.extend_from_slice(value.as_bytes());
}

fn write_u16(bytes: &mut Vec<u8>, value: u16) {
    bytes.extend_from_slice(&value.to_le_bytes());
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

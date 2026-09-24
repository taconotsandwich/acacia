use super::*;

use std::ops::Range;

fn clip(id: u32) -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::Clip {
        id: AnimationNodeId(id),
        clip: AssetId::new().into(),
        speed_parameter: None,
    }
}

fn blend(id: u32, a: u32, b: u32) -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::Blend {
        id: AnimationNodeId(id),
        a: AnimationNodeId(a),
        b: AnimationNodeId(b),
        alpha_parameter: AnimationParameterId(1),
    }
}

fn mirror(id: u32, input: u32) -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::Mirror {
        id: AnimationNodeId(id),
        input: AnimationNodeId(input),
        mirror_map_id: AssetId::new(),
    }
}

/// A machine with one state per pose and no transitions.
fn machine(id: u32, poses: &[u32]) -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::StateMachine {
        id: AnimationNodeId(id),
        states: poses
            .iter()
            .enumerate()
            .map(|(index, pose)| AnimationStateDescriptor {
                name: format!("s{index}"),
                pose: AnimationNodeId(*pose),
                tags: Vec::new(),
            })
            .collect(),
        transitions: Vec::new(),
    }
}

fn compile(nodes: Vec<AnimationNodeDescriptor>, output: u32) -> AnimationGraph {
    compile_descriptor(&AnimationGraphDescriptor {
        skeleton_id: AssetId::NIL,
        parameters: vec![AnimationParameterDescriptor {
            id: AnimationParameterId(1),
            name: "alpha".to_string(),
            default_value: AnimationParameterDefault::Float(0.5),
        }],
        slots: Vec::new(),
        nodes,
        output: AnimationNodeId(output),
    })
    .expect("compile descriptor")
}

/// The descriptor id of each compiled node, in order, without the output.
fn order(graph: &AnimationGraph) -> Vec<u32> {
    graph
        .state_metadata
        .iter()
        .filter_map(|info| info.node_name.rsplit('_').next()?.parse().ok())
        .collect()
}

/// The pose and owned nodes of each state of machine `id`.
fn states(graph: &AnimationGraph, id: u32) -> Vec<(Option<u16>, Range<u16>)> {
    let index = order(graph).iter().position(|node| *node == id);
    let Some(GraphNode::StateMachine { states, .. }) = index.map(|index| &graph.nodes[index])
    else {
        panic!("node {id} is not a state machine");
    };
    states
        .iter()
        .map(|state| (state.pose, state.nodes.clone()))
        .collect()
}

#[test]
fn a_graph_without_machines_keeps_its_topological_order() {
    let graph = compile(vec![mirror(4, 2), clip(2), blend(3, 1, 2), clip(1)], 4);
    assert_eq!(order(&graph), [1, 2, 3, 4]);
}

#[test]
fn a_nested_machine_and_its_states_nodes_sit_inside_the_outer_state() {
    let graph = compile(
        vec![
            clip(1),
            clip(2),
            machine(3, &[1, 2]),
            clip(4),
            machine(5, &[3, 4]),
        ],
        5,
    );
    assert_eq!(order(&graph), [5, 3, 1, 2, 4]);
    assert_eq!(states(&graph, 5), [(Some(1), 1..4), (Some(4), 4..5)]);
    assert_eq!(states(&graph, 3), [(Some(2), 2..3), (Some(3), 3..4)]);
}

#[test]
fn states_sharing_a_pose_own_nothing() {
    let graph = compile(vec![clip(1), clip(2), machine(3, &[1, 1, 2])], 3);
    assert_eq!(order(&graph), [1, 3, 2]);
    assert_eq!(
        states(&graph, 3),
        [(Some(0), 2..2), (Some(0), 2..2), (Some(2), 2..3)]
    );
}

#[test]
fn a_pose_used_outside_its_machine_is_owned_by_no_state() {
    let graph = compile(
        vec![clip(1), clip(2), machine(3, &[1, 2]), blend(4, 3, 1)],
        4,
    );
    assert_eq!(order(&graph), [1, 3, 2, 4]);
    assert_eq!(states(&graph, 3), [(Some(0), 2..2), (Some(2), 2..3)]);
}

#[test]
fn a_pose_feeding_an_unused_node_is_owned_by_no_state() {
    let graph = compile(vec![clip(1), clip(2), machine(3, &[1, 2]), mirror(4, 1)], 3);
    assert_eq!(order(&graph), [1, 3, 2, 4]);
    assert_eq!(states(&graph, 3), [(Some(0), 2..2), (Some(2), 2..3)]);
}

#[test]
fn a_node_feeding_two_states_is_owned_by_neither() {
    let graph = compile(
        vec![
            clip(1),
            clip(2),
            clip(3),
            blend(4, 1, 2),
            blend(5, 1, 3),
            machine(6, &[4, 5]),
        ],
        6,
    );
    assert_eq!(order(&graph), [1, 6, 2, 4, 3, 5]);
    assert_eq!(states(&graph, 6), [(Some(3), 2..4), (Some(5), 4..6)]);
}

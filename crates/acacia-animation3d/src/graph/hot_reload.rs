//! Hot reload: state transfer between old and new compiled graph versions.

use std::collections::HashSet;

use crate::graph::eval::GraphInstance;
use crate::graph::node::{AnimationGraph, GraphNode, STATE_MACHINE_STATE_BYTES};

/// Transfer state from an old graph instance to a new one.
/// Matches nodes by stable debug metadata and copies only the state ranges owned
/// by equivalent node kinds. Unmatched nodes keep default state.
pub fn transfer_state(
    old_instance: &GraphInstance,
    old_graph: &AnimationGraph,
    new_graph: &AnimationGraph,
) -> GraphInstance {
    let mut new_instance =
        GraphInstance::from_handle(old_instance.graph.clone(), new_graph.state_size);

    new_instance.runtime.previous_previous_output_pose =
        old_instance.runtime.previous_previous_output_pose.clone();
    new_instance.runtime.previous_output_pose = old_instance.runtime.previous_output_pose.clone();
    new_instance.runtime.previous_entity_global = old_instance.runtime.previous_entity_global;

    let mut used_old_nodes = HashSet::new();
    for (new_index, new_meta) in new_graph.state_metadata.iter().enumerate() {
        let Some(new_node) = new_graph.nodes.get(new_index) else {
            continue;
        };
        let Some(old_index) =
            old_graph
                .state_metadata
                .iter()
                .enumerate()
                .find_map(|(old_index, old_meta)| {
                    if used_old_nodes.contains(&old_index) {
                        return None;
                    }
                    if old_meta.node_name == new_meta.node_name
                        && old_meta.node_type == new_meta.node_type
                    {
                        Some(old_index)
                    } else {
                        None
                    }
                })
        else {
            continue;
        };
        let Some(old_node) = old_graph.nodes.get(old_index) else {
            continue;
        };

        used_old_nodes.insert(old_index);
        copy_node_state(
            old_node,
            new_node,
            &old_instance.state,
            &mut new_instance.state,
        );
        copy_node_runtime(old_node, new_node, old_instance, &mut new_instance);
    }
    new_instance
}

fn copy_state_range(
    old_state: &[u8],
    new_state: &mut [u8],
    old_offset: u32,
    new_offset: u32,
    size: u32,
) {
    let old_start = old_offset as usize;
    let new_start = new_offset as usize;
    let size = size as usize;
    let old_end = old_start.saturating_add(size);
    let new_end = new_start.saturating_add(size);
    if old_end > old_state.len() || new_end > new_state.len() {
        return;
    }
    new_state[new_start..new_end].copy_from_slice(&old_state[old_start..old_end]);
}

fn copy_node_state(
    old_node: &GraphNode,
    new_node: &GraphNode,
    old_state: &[u8],
    new_state: &mut [u8],
) {
    match (old_node, new_node) {
        (
            GraphNode::SampleClip {
                cursor_offset: old_offset,
                ..
            },
            GraphNode::SampleClip {
                cursor_offset: new_offset,
                ..
            },
        ) => copy_state_range(old_state, new_state, *old_offset, *new_offset, 4),
        (
            GraphNode::BlendSpace1D {
                entries: old_entries,
                ..
            },
            GraphNode::BlendSpace1D {
                entries: new_entries,
                ..
            },
        ) => {
            for new_entry in new_entries {
                let Some(old_entry) = old_entries.iter().find(|old_entry| {
                    old_entry.clip_id == new_entry.clip_id
                        && old_entry.position == new_entry.position
                }) else {
                    continue;
                };
                copy_state_range(
                    old_state,
                    new_state,
                    old_entry.cursor_offset,
                    new_entry.cursor_offset,
                    4,
                );
            }
        }
        (
            GraphNode::BlendSpace2D {
                entries: old_entries,
                ..
            },
            GraphNode::BlendSpace2D {
                entries: new_entries,
                ..
            },
        ) => {
            for new_entry in new_entries {
                let Some(old_entry) = old_entries.iter().find(|old_entry| {
                    old_entry.clip_id == new_entry.clip_id
                        && old_entry.position == new_entry.position
                }) else {
                    continue;
                };
                copy_state_range(
                    old_state,
                    new_state,
                    old_entry.cursor_offset,
                    new_entry.cursor_offset,
                    4,
                );
            }
        }
        (
            GraphNode::StateMachine {
                state_offset: old_offset,
                ..
            },
            GraphNode::StateMachine {
                state_offset: new_offset,
                ..
            },
        ) => copy_state_range(
            old_state,
            new_state,
            *old_offset,
            *new_offset,
            STATE_MACHINE_STATE_BYTES,
        ),
        (
            GraphNode::MotionMatch {
                state_offset: old_offset,
                ..
            },
            GraphNode::MotionMatch {
                state_offset: new_offset,
                ..
            },
        ) => copy_state_range(old_state, new_state, *old_offset, *new_offset, 16),
        (
            GraphNode::Inertialize {
                state_offset: old_offset,
                ..
            },
            GraphNode::Inertialize {
                state_offset: new_offset,
                ..
            },
        ) => copy_state_range(old_state, new_state, *old_offset, *new_offset, 64),
        (
            GraphNode::FootPlacement {
                state_offset: old_offset,
                ..
            },
            GraphNode::FootPlacement {
                state_offset: new_offset,
                ..
            },
        ) => copy_state_range(old_state, new_state, *old_offset, *new_offset, 32),
        _ => {}
    }
}

fn copy_node_runtime(
    old_node: &GraphNode,
    new_node: &GraphNode,
    old_instance: &GraphInstance,
    new_instance: &mut GraphInstance,
) {
    if let (
        GraphNode::Inertialize {
            state_offset: old_offset,
            ..
        },
        GraphNode::Inertialize {
            state_offset: new_offset,
            ..
        },
    ) = (old_node, new_node)
    {
        if let Some(state) = old_instance.runtime.inertializers.get(old_offset).cloned() {
            new_instance
                .runtime
                .inertializers
                .insert(*new_offset, state);
        }
    } else if let (
        GraphNode::MotionMatch {
            state_offset: old_offset,
            ..
        },
        GraphNode::MotionMatch {
            state_offset: new_offset,
            ..
        },
    ) = (old_node, new_node)
    {
        if let Some(state) = old_instance
            .runtime
            .motion_match_inertializers
            .get(old_offset)
            .cloned()
        {
            new_instance
                .runtime
                .motion_match_inertializers
                .insert(*new_offset, state);
        }
    } else if let (
        GraphNode::StateMachine {
            state_offset: old_offset,
            ..
        },
        GraphNode::StateMachine {
            state_offset: new_offset,
            ..
        },
    ) = (old_node, new_node)
    {
        if let Some(pose) = old_instance
            .runtime
            .state_machine_transition_poses
            .get(old_offset)
            .cloned()
        {
            new_instance
                .runtime
                .state_machine_transition_poses
                .insert(*new_offset, pose);
        }
        if let Some(delta) = old_instance
            .runtime
            .state_machine_transition_deltas
            .get(old_offset)
            .copied()
        {
            new_instance
                .runtime
                .state_machine_transition_deltas
                .insert(*new_offset, delta);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::eval::InertializeRuntimeState;
    use crate::graph::node::{AnimationGraph, GraphNode, StateDebugInfo};
    use crate::graph::parameter::ParameterLayout;
    use crate::inertialization::InertializationState;
    use acacia_core::AssetId;

    #[test]
    fn test_transfer_state_fresh() {
        let old_graph = AnimationGraph {
            skeleton_id: AssetId::NIL,
            nodes: Vec::new(),
            parameter_layout: ParameterLayout::default(),
            clip_references: Vec::new(),
            max_concurrent_poses: 4,
            state_size: 16,
            state_metadata: Vec::new(),
        };
        let new_graph = AnimationGraph {
            skeleton_id: AssetId::NIL,
            nodes: Vec::new(),
            parameter_layout: ParameterLayout::default(),
            clip_references: Vec::new(),
            max_concurrent_poses: 4,
            state_size: 32,
            state_metadata: Vec::new(),
        };

        let old_instance = GraphInstance::new(AssetId::default(), 16);
        let new_instance = transfer_state(&old_instance, &old_graph, &new_graph);

        assert_eq!(
            new_instance.graph_id(),
            old_instance.graph_id(),
            "hot-reload should keep the graph asset handle, not use clip references"
        );
        assert_eq!(new_instance.state.len(), 32);
    }

    #[test]
    fn test_transfer_state_matches_node_identity_not_offsets() {
        let clip_id = AssetId::new();
        let mut old_graph = AnimationGraph {
            skeleton_id: AssetId::NIL,
            nodes: vec![
                GraphNode::SampleClip {
                    clip_id,
                    cursor_offset: 0,
                    speed_param: None,
                    out: 0,
                },
                GraphNode::Inertialize {
                    input: 0,
                    duration: 0.2,
                    state_offset: 4,
                    out: 1,
                },
                GraphNode::Output { input: 1 },
            ],
            parameter_layout: ParameterLayout::default(),
            clip_references: vec![clip_id],
            max_concurrent_poses: 2,
            state_size: 68,
            state_metadata: Vec::new(),
        };
        old_graph.state_metadata = vec![
            StateDebugInfo {
                node_name: "clip".to_string(),
                editor_position: [0.0, 0.0],
                node_type: "PlayClip".to_string(),
            },
            StateDebugInfo {
                node_name: "inertialize".to_string(),
                editor_position: [0.0, 0.0],
                node_type: "Inertialize".to_string(),
            },
            StateDebugInfo {
                node_name: "output".to_string(),
                editor_position: [0.0, 0.0],
                node_type: "Output".to_string(),
            },
        ];

        let mut new_graph = old_graph.clone();
        new_graph.nodes = vec![
            GraphNode::SampleClip {
                clip_id,
                cursor_offset: 64,
                speed_param: None,
                out: 0,
            },
            GraphNode::Inertialize {
                input: 0,
                duration: 0.2,
                state_offset: 0,
                out: 1,
            },
            GraphNode::Output { input: 1 },
        ];
        new_graph.state_size = 128;

        let mut old_instance = GraphInstance::new(AssetId::new(), old_graph.state_size);
        old_instance.state[0..4].copy_from_slice(&3.25_f32.to_le_bytes());
        for byte in &mut old_instance.state[4..68] {
            *byte = 7;
        }
        old_instance.runtime.inertializers.insert(
            4,
            InertializeRuntimeState {
                inertialization: InertializationState::new(1),
                previous_target: None,
            },
        );

        let new_instance = transfer_state(&old_instance, &old_graph, &new_graph);

        assert_eq!(
            f32::from_le_bytes(new_instance.state[64..68].try_into().unwrap()),
            3.25
        );
        assert!(new_instance.state[0..64].iter().all(|byte| *byte == 7));
        assert!(new_instance.runtime.inertializers.contains_key(&0));
        assert!(!new_instance.runtime.inertializers.contains_key(&4));
    }
}

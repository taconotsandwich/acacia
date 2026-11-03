//! Hot reload: state transfer between old and new compiled graph versions.

use std::collections::HashSet;

use crate::graph::eval::GraphInstance;
use crate::graph::node::{
    AnimationGraph, FOOT_PLACEMENT_STATE_BYTES, GraphNode, INERTIALIZE_STATE_BYTES,
    LOOK_AT_BONE_STATE_BYTES, MOTION_MATCH_STATE_BYTES, STATE_MACHINE_STATE_BYTES,
};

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
                    old_entry.clip == new_entry.clip && old_entry.position == new_entry.position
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
                    old_entry.clip == new_entry.clip && old_entry.position == new_entry.position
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
        ) => copy_state_range(
            old_state,
            new_state,
            *old_offset,
            *new_offset,
            MOTION_MATCH_STATE_BYTES,
        ),
        (
            GraphNode::Inertialize {
                state_offset: old_offset,
                ..
            },
            GraphNode::Inertialize {
                state_offset: new_offset,
                ..
            },
        ) => copy_state_range(
            old_state,
            new_state,
            *old_offset,
            *new_offset,
            INERTIALIZE_STATE_BYTES,
        ),
        (
            GraphNode::FootPlacement {
                state_offset: old_offset,
                ..
            },
            GraphNode::FootPlacement {
                state_offset: new_offset,
                ..
            },
        ) => copy_state_range(
            old_state,
            new_state,
            *old_offset,
            *new_offset,
            FOOT_PLACEMENT_STATE_BYTES,
        ),
        (
            GraphNode::LookAt {
                config: old_config,
                state_offset: old_offset,
                ..
            },
            GraphNode::LookAt {
                config: new_config,
                state_offset: new_offset,
                ..
            },
        ) => {
            for (new_index, new_bone) in new_config.bone_chain.iter().enumerate() {
                let Some(old_index) = old_config
                    .bone_chain
                    .iter()
                    .position(|old_bone| old_bone == new_bone)
                else {
                    continue;
                };
                copy_state_range(
                    old_state,
                    new_state,
                    *old_offset + old_index as u32 * LOOK_AT_BONE_STATE_BYTES,
                    *new_offset + new_index as u32 * LOOK_AT_BONE_STATE_BYTES,
                    LOOK_AT_BONE_STATE_BYTES,
                );
            }
        }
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
            id: old_id,
            state_offset: old_offset,
            ..
        },
        GraphNode::StateMachine {
            id: new_id,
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
        if let Some(channel) = old_instance
            .runtime
            .state_machine_channels
            .get(old_id)
            .cloned()
        {
            new_instance
                .runtime
                .state_machine_channels
                .insert(*new_id, channel);
        }
    }
}

#[cfg(test)]
#[path = "../tests/graph/hot_reload/mod.rs"]
mod tests;

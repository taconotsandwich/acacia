//! Hot-reload state transfer between old and new compiled [`AnimationGraph2D`]
//! revisions, matching nodes by `(node_name, node_type)`.

use std::collections::HashSet;

use super::eval::{CHANNEL_TARGET_OFFSET, GraphInstance2D, write_u16};
use super::node::{AnimationGraph2D, GraphNode2D, PLAYBACK_CHANNEL_NO_TARGET_2D, PLAYBACK_CHANNEL_STATE_BYTES_2D};

/// Transfers compatible per-node state from `old_instance` (running `old_graph`)
/// into a new [`GraphInstance2D`] sized for `new_graph`. Unmatched nodes start
/// from defaults; callers settle any dropped channel playbacks as `TargetLost`.
pub fn transfer_state_2d(
    old_instance: &GraphInstance2D,
    old_graph: &AnimationGraph2D,
    new_graph: &AnimationGraph2D,
) -> GraphInstance2D {
    let mut new_instance = GraphInstance2D::from_handle(old_instance.graph.clone(), new_graph.state_size);
    for node in &new_graph.nodes {
        if let GraphNode2D::PlaybackChannel { state_offset, .. } = node {
            write_u16(
                &mut new_instance.state,
                *state_offset + CHANNEL_TARGET_OFFSET,
                PLAYBACK_CHANNEL_NO_TARGET_2D,
            );
        }
    }

    let mut used_old_nodes = HashSet::new();
    for (new_index, new_meta) in new_graph.state_metadata.iter().enumerate() {
        let Some(new_node) = new_graph.nodes.get(new_index) else {
            continue;
        };
        let Some(old_index) = old_graph
            .state_metadata
            .iter()
            .enumerate()
            .find_map(|(old_index, old_meta)| {
                if used_old_nodes.contains(&old_index) {
                    return None;
                }
                (old_meta.node_name == new_meta.node_name && old_meta.node_type == new_meta.node_type)
                    .then_some(old_index)
            })
        else {
            continue;
        };
        let Some(old_node) = old_graph.nodes.get(old_index) else {
            continue;
        };

        used_old_nodes.insert(old_index);
        copy_node_state(old_node, new_node, &old_instance.state, &mut new_instance.state);
        copy_node_runtime(old_node, new_node, old_instance, &mut new_instance);
    }

    new_instance
}

fn copy_state_range(old_state: &[u8], new_state: &mut [u8], old_offset: u32, new_offset: u32, size: u32) {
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

fn copy_node_state(old_node: &GraphNode2D, new_node: &GraphNode2D, old_state: &[u8], new_state: &mut [u8]) {
    match (old_node, new_node) {
        (
            GraphNode2D::Clip {
                cursor_offset: old_offset,
                ..
            },
            GraphNode2D::Clip {
                cursor_offset: new_offset,
                ..
            },
        ) => copy_state_range(old_state, new_state, *old_offset, *new_offset, 4),
        (
            GraphNode2D::BlendSpace1D {
                entries: old_entries, ..
            },
            GraphNode2D::BlendSpace1D {
                entries: new_entries, ..
            },
        ) => {
            for new_entry in new_entries {
                if let Some(old_entry) = old_entries
                    .iter()
                    .find(|e| e.clip_id == new_entry.clip_id && e.position == new_entry.position)
                {
                    copy_state_range(
                        old_state,
                        new_state,
                        old_entry.cursor_offset,
                        new_entry.cursor_offset,
                        4,
                    );
                }
            }
        }
        (
            GraphNode2D::BlendSpace2D {
                entries: old_entries, ..
            },
            GraphNode2D::BlendSpace2D {
                entries: new_entries, ..
            },
        ) => {
            for new_entry in new_entries {
                if let Some(old_entry) = old_entries
                    .iter()
                    .find(|e| e.clip_id == new_entry.clip_id && e.position == new_entry.position)
                {
                    copy_state_range(
                        old_state,
                        new_state,
                        old_entry.cursor_offset,
                        new_entry.cursor_offset,
                        4,
                    );
                }
            }
        }
        (
            GraphNode2D::PlaybackChannel {
                state_offset: old_offset,
                ..
            },
            GraphNode2D::PlaybackChannel {
                state_offset: new_offset,
                ..
            },
        ) => copy_state_range(
            old_state,
            new_state,
            *old_offset,
            *new_offset,
            PLAYBACK_CHANNEL_STATE_BYTES_2D,
        ),
        _ => {}
    }
}

fn copy_node_runtime(
    old_node: &GraphNode2D,
    new_node: &GraphNode2D,
    old_instance: &GraphInstance2D,
    new_instance: &mut GraphInstance2D,
) {
    if let (
        GraphNode2D::PlaybackChannel {
            id: old_id,
            state_offset: old_offset,
            ..
        },
        GraphNode2D::PlaybackChannel {
            id: new_id,
            state_offset: new_offset,
            ..
        },
    ) = (old_node, new_node)
    {
        if let Some(pose) = old_instance.runtime.channel_fade_poses.get(old_offset).cloned() {
            new_instance.runtime.channel_fade_poses.insert(*new_offset, pose);
        }
        if let Some(channel) = old_instance.runtime.playback_channels.get(old_id).cloned() {
            new_instance.runtime.playback_channels.insert(*new_id, channel);
        }
    }
}

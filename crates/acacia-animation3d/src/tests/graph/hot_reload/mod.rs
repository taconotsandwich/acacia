use super::*;
use crate::graph::eval::InertializeRuntimeState;
use crate::graph::node::{AnimationGraph3D, BlendEntry2D, GraphNode, StateDebugInfo};
use crate::graph::parameter::ParameterLayout;
use crate::inertialization::InertializationState;
use acacia_core::AssetId;

#[test]
fn test_transfer_state_fresh() {
    let old_graph = AnimationGraph3D {
        skeleton_id: AssetId::NIL,
        nodes: Vec::new(),
        parameter_layout: ParameterLayout::default(),
        clip_references: Vec::new(),
        max_concurrent_poses: 4,
        state_size: 16,
        state_metadata: Vec::new(),
    };
    let new_graph = AnimationGraph3D {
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
    let mut old_graph = AnimationGraph3D {
        skeleton_id: AssetId::NIL,
        nodes: vec![
            GraphNode::SampleClip {
                clip: clip_id.into(),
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
            source_node: None,
            node_name: "clip".to_string(),
            editor_position: [0.0, 0.0],
            node_type: "PlayClip".to_string(),
            source_id: 0,
        },
        StateDebugInfo {
            source_node: None,
            node_name: "inertialize".to_string(),
            editor_position: [0.0, 0.0],
            node_type: "Inertialize".to_string(),
            source_id: 0,
        },
        StateDebugInfo {
            source_node: None,
            node_name: "output".to_string(),
            editor_position: [0.0, 0.0],
            node_type: "Output".to_string(),
            source_id: 0,
        },
    ];

    let mut new_graph = old_graph.clone();
    new_graph.nodes = vec![
        GraphNode::SampleClip {
            clip: clip_id.into(),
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

    assert_eq!(f32::from_le_bytes(new_instance.state[64..68].try_into().unwrap()), 3.25);
    assert!(new_instance.state[0..64].iter().all(|byte| *byte == 7));
    assert!(new_instance.runtime.inertializers.contains_key(&0));
    assert!(!new_instance.runtime.inertializers.contains_key(&4));
}

fn blend_space_2d(entries: Vec<BlendEntry2D>, state_size: u32) -> AnimationGraph3D {
    AnimationGraph3D {
        skeleton_id: AssetId::NIL,
        nodes: vec![GraphNode::BlendSpace2D {
            entries,
            param_x: 0,
            param_y: 1,
            sync: None,
            out: 0,
        }],
        parameter_layout: ParameterLayout::default(),
        clip_references: Vec::new(),
        max_concurrent_poses: 1,
        state_size,
        state_metadata: vec![StateDebugInfo {
            source_node: None,
            node_name: "locomotion".to_string(),
            editor_position: [0.0, 0.0],
            node_type: "BlendSpace2D".to_string(),
            source_id: 0,
        }],
    }
}

fn entry_2d(clip: AssetId, position: [f32; 2], cursor_offset: u32) -> BlendEntry2D {
    BlendEntry2D {
        position,
        clip: clip.into(),
        cursor_offset,
    }
}

fn cursor(instance: &GraphInstance, offset: usize) -> f32 {
    f32::from_le_bytes(instance.state[offset..offset + 4].try_into().unwrap())
}

#[test]
fn a_reloaded_2d_blend_space_keeps_each_unchanged_entry_cursor() {
    let [idle, walk, run] = [AssetId::new(), AssetId::new(), AssetId::new()];
    let old_graph = blend_space_2d(
        vec![
            entry_2d(idle, [0.0, 0.0], 0),
            entry_2d(walk, [1.0, 0.0], 4),
            entry_2d(run, [2.0, 0.0], 8),
        ],
        12,
    );
    // The same idle and walk entries at new offsets, the run entry moved and
    // another clip where it was.
    let new_graph = blend_space_2d(
        vec![
            entry_2d(walk, [1.0, 0.0], 0),
            entry_2d(idle, [0.0, 0.0], 4),
            entry_2d(run, [2.0, 1.0], 8),
            entry_2d(walk, [2.0, 0.0], 12),
        ],
        16,
    );
    let mut old_instance = GraphInstance::new(AssetId::new(), old_graph.state_size);
    for (offset, value) in [(0, 0.5_f32), (4, 1.25), (8, 2.75)] {
        old_instance.state[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    let new_instance = transfer_state(&old_instance, &old_graph, &new_graph);

    assert_eq!(cursor(&new_instance, 0), 1.25);
    assert_eq!(cursor(&new_instance, 4), 0.5);
    assert_eq!(cursor(&new_instance, 8), 0.0);
    assert_eq!(cursor(&new_instance, 12), 0.0);
}

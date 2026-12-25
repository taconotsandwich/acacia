use super::*;
use acacia_animation_core::AnimationParameters;
use glam::Vec3;

mod ownership;

fn asset(_name: &str) -> AssetId {
    AssetId::new()
}

fn write_u8(bytes: &mut Vec<u8>, value: u8) {
    bytes.push(value);
}

fn write_u16(bytes: &mut Vec<u8>, value: u16) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn write_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn write_f32(bytes: &mut Vec<u8>, value: f32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn write_string(bytes: &mut Vec<u8>, value: &str) {
    write_u32(bytes, value.len() as u32);
    bytes.extend_from_slice(value.as_bytes());
}

fn write_asset(bytes: &mut Vec<u8>, asset: AssetId) {
    bytes.extend_from_slice(asset.value().as_bytes());
}

#[test]
fn animation_graph_loader_decodes_runtime_binary_shape() {
    let graph_id = AssetId::new();
    let clip_id = AssetId::new();
    let mut bytes = Vec::new();
    bytes.extend_from_slice(ANIMATION_GRAPH_MAGIC);
    write_u16(&mut bytes, ANIMATION_GRAPH_BINARY_VERSION);
    write_u16(&mut bytes, 0);
    write_asset(&mut bytes, AssetId::NIL);

    write_u32(&mut bytes, 1);
    write_u32(&mut bytes, 1);
    write_string(&mut bytes, "speed");
    write_u8(&mut bytes, 0);
    write_f32(&mut bytes, 1.0);

    write_u32(&mut bytes, 1);
    write_u32(&mut bytes, 1);
    write_string(&mut bytes, "UpperBody");

    write_u32(&mut bytes, 2);
    write_u8(&mut bytes, 0);
    write_u32(&mut bytes, 1);
    write_asset(&mut bytes, clip_id);
    write_u8(&mut bytes, 0);
    write_u8(&mut bytes, 1);
    write_u32(&mut bytes, 1);

    write_u8(&mut bytes, 16);
    write_u32(&mut bytes, 2);
    write_u32(&mut bytes, 1);
    write_u32(&mut bytes, 1);
    write_u8(&mut bytes, 1);
    write_u32(&mut bytes, 1);
    write_f32(&mut bytes, 1.0);

    write_u32(&mut bytes, 2);
    write_u32(&mut bytes, 0);

    let loader = AnimationGraph3DLoader;
    let mut ctx = LoadContext::new(graph_id);
    let compiled = loader.load(&bytes, &mut ctx).expect("load graph");

    assert_eq!(
        acacia_animation_core::engine::parameter_layout_float_index(&compiled.parameter_layout, "speed"),
        Some(0)
    );
    assert_eq!(compiled.clip_references, vec![clip_id]);
    assert_eq!(ctx.dependencies, vec![clip_id]);
    assert!(matches!(compiled.nodes.last(), Some(GraphNode::Output { .. })));
    assert!(compiled.nodes.iter().any(|node| {
        matches!(
            node,
            GraphNode::MontageSlot {
                slot_name,
                mask: Some(_),
                ..
            } if slot_name == "UpperBody"
        )
    }));
}

#[test]
fn encode_clip_graph_descriptor_loads_single_clip_graph() {
    let graph_id = AssetId::new();
    let skeleton_id = AssetId::new();
    let clip_id = AssetId::new();
    let bytes = encode_clip_graph_descriptor(skeleton_id, clip_id);

    let loader = AnimationGraph3DLoader;
    let mut ctx = LoadContext::new(graph_id);
    let compiled = loader.load(&bytes, &mut ctx).expect("load graph");

    assert_eq!(compiled.clip_references, vec![clip_id]);
    assert_eq!(ctx.dependencies, vec![skeleton_id, clip_id]);
}

#[test]
fn compile_descriptor_builds_typed_graph() {
    let speed = AnimationParameterId(1);
    let grounded = AnimationParameterId(2);
    let jump = AnimationParameterId(3);
    let idle = AnimationNodeId(1);
    let walk = AnimationNodeId(2);
    let blend = AnimationNodeId(3);
    let air = AnimationNodeId(4);
    let playback_channel = AnimationNodeId(5);

    let descriptor = AnimationGraphDescriptor {
        source_nodes: Vec::new(),
        skeleton_id: asset("skeleton:hero"),
        parameters: vec![
            AnimationParameterDescriptor::float(speed, "speed", 0.0),
            AnimationParameterDescriptor::bool(grounded, "grounded", true),
            AnimationParameterDescriptor::trigger(jump, "jump"),
        ],
        slots: Vec::new(),
        nodes: vec![
            AnimationNodeDescriptor::Clip {
                id: idle,
                clip: (asset("clip:idle")).into(),
                speed_parameter: None,
            },
            AnimationNodeDescriptor::Clip {
                id: walk,
                clip: (asset("clip:walk")).into(),
                speed_parameter: Some(speed),
            },
            AnimationNodeDescriptor::Blend {
                id: blend,
                a: idle,
                b: walk,
                alpha_parameter: speed,
            },
            AnimationNodeDescriptor::Clip {
                id: air,
                clip: (asset("clip:air")).into(),
                speed_parameter: None,
            },
            AnimationNodeDescriptor::PlaybackChannel {
                id: playback_channel,
                states: vec![
                    AnimationStateDescriptor {
                        name: "Grounded".to_string(),
                        pose: blend,
                        tags: vec!["Locomotion".to_string()],
                    },
                    AnimationStateDescriptor {
                        name: "Air".to_string(),
                        pose: air,
                        tags: Vec::new(),
                    },
                ],
            },
        ],
        output: playback_channel,
    };

    let compiled = compile_descriptor(&descriptor).expect("compile descriptor");

    assert_eq!(
        acacia_animation_core::engine::parameter_layout_float_index(&compiled.parameter_layout, "speed"),
        Some(0)
    );
    assert_eq!(
        acacia_animation_core::engine::parameter_layout_bool_index(&compiled.parameter_layout, "grounded"),
        Some(0)
    );
    assert_eq!(
        acacia_animation_core::engine::parameter_layout_trigger_index(&compiled.parameter_layout, "jump"),
        Some(0)
    );
    assert_eq!(compiled.max_concurrent_poses, 5);
    assert_eq!(compiled.clip_references.len(), 3);
    assert!(matches!(compiled.nodes.last(), Some(GraphNode::Output { .. })));
    let state_node = compiled
        .nodes
        .iter()
        .find_map(|node| match node {
            GraphNode::PlaybackChannel { states, .. } => Some(states),
            _ => None,
        })
        .expect("playback channel node");
    // The channel precedes the nodes its states own: Grounded's idle, walk
    // and blend, then Air's clip.
    assert_eq!(state_node[0].pose, Some(3));
    assert_eq!(state_node[0].nodes, 1..4);
    assert_eq!(state_node[1].nodes, 4..5);
}

#[test]
fn compiled_parameter_layout_seeds_authored_defaults() {
    let descriptor = AnimationGraphDescriptor {
        source_nodes: Vec::new(),
        skeleton_id: AssetId::NIL,
        parameters: vec![
            AnimationParameterDescriptor::float(AnimationParameterId(1), "speed", 1.25),
            AnimationParameterDescriptor::bool(AnimationParameterId(2), "grounded", true),
            AnimationParameterDescriptor::int(AnimationParameterId(3), "stance", -2),
            AnimationParameterDescriptor::vec3(AnimationParameterId(4), "look_target", Vec3::new(0.0, 1.4, 5.0)),
        ],
        slots: Vec::new(),
        nodes: vec![AnimationNodeDescriptor::Clip {
            id: AnimationNodeId(1),
            clip: (asset("clip:idle")).into(),
            speed_parameter: None,
        }],
        output: AnimationNodeId(1),
    };

    let compiled = compile_descriptor(&descriptor).expect("compile descriptor");
    let layout = &compiled.parameter_layout;
    let parameters = AnimationParameters::new(layout);

    assert_eq!(
        parameters.vec3(acacia_animation_core::engine::parameter_layout_vec3_index(layout, "look_target").unwrap()),
        Vec3::new(0.0, 1.4, 5.0)
    );
    assert_eq!(
        parameters.float(acacia_animation_core::engine::parameter_layout_float_index(layout, "speed").unwrap()),
        1.25
    );
    assert!(
        parameters.bool_val(acacia_animation_core::engine::parameter_layout_bool_index(layout, "grounded").unwrap())
    );
    assert_eq!(
        parameters.int(acacia_animation_core::engine::parameter_layout_int_index(layout, "stance").unwrap()),
        -2
    );
}

#[test]
fn compile_descriptor_allocates_look_at_state_per_chain_bone() {
    let target = AnimationParameterId(1);
    let rest_pose = AnimationNodeId(1);
    let look_at = AnimationNodeId(2);
    let descriptor = AnimationGraphDescriptor {
        source_nodes: Vec::new(),
        skeleton_id: asset("skeleton:look-at"),
        parameters: vec![AnimationParameterDescriptor::vec3(target, "target", Vec3::Z)],
        slots: Vec::new(),
        nodes: vec![
            AnimationNodeDescriptor::RestPose { id: rest_pose },
            AnimationNodeDescriptor::LookAt {
                id: look_at,
                input: rest_pose,
                config: AnimationLookAtNodeDescriptor {
                    bone_chain: vec![3, 5, 8],
                    chain_weights: vec![0.5, 0.75, 1.0],
                    target_parameter: target,
                    clamp_horizontal: 60.0,
                    clamp_vertical: 30.0,
                    speed: 8.0,
                },
            },
        ],
        output: look_at,
    };

    let compiled = compile_descriptor(&descriptor).expect("compile look-at descriptor");

    assert_eq!(compiled.state_size, 48);
    assert!(matches!(&compiled.nodes[1], GraphNode::LookAt { state_offset: 0, .. }));
}

#[test]
fn compile_descriptor_rejects_parameter_kind_mismatch() {
    let speed = AnimationParameterId(1);
    let a = AnimationNodeId(1);
    let b = AnimationNodeId(2);
    let blend = AnimationNodeId(3);
    let descriptor = AnimationGraphDescriptor {
        source_nodes: Vec::new(),
        skeleton_id: AssetId::NIL,
        parameters: vec![AnimationParameterDescriptor::bool(speed, "speed", false)],
        slots: Vec::new(),
        nodes: vec![
            AnimationNodeDescriptor::Clip {
                id: a,
                clip: (asset("clip:a")).into(),
                speed_parameter: None,
            },
            AnimationNodeDescriptor::Clip {
                id: b,
                clip: (asset("clip:b")).into(),
                speed_parameter: None,
            },
            AnimationNodeDescriptor::Blend {
                id: blend,
                a,
                b,
                alpha_parameter: speed,
            },
        ],
        output: blend,
    };

    assert!(matches!(
        compile_descriptor(&descriptor),
        Err(DescriptorCompileError::ParameterKindMismatch { .. })
    ));
}

fn rest_pose_graph(node_count: u32) -> AnimationGraphDescriptor {
    AnimationGraphDescriptor {
        source_nodes: Vec::new(),
        skeleton_id: asset("skeleton:hero"),
        parameters: Vec::new(),
        slots: Vec::new(),
        nodes: (1..=node_count)
            .map(|id| AnimationNodeDescriptor::RestPose {
                id: AnimationNodeId(id),
            })
            .collect(),
        output: AnimationNodeId(1),
    }
}

#[test]
fn compile_descriptor_gives_each_of_255_nodes_its_own_pose_slot() {
    let compiled = compile_descriptor(&rest_pose_graph(255)).expect("compile 255 nodes");

    assert_eq!(compiled.max_concurrent_poses, 255);
}

#[test]
fn compile_descriptor_rejects_a_graph_with_more_nodes_than_pose_slots() {
    assert!(matches!(
        compile_descriptor(&rest_pose_graph(256)),
        Err(DescriptorCompileError::TooManyNodes { count: 256, max: 255 })
    ));
}

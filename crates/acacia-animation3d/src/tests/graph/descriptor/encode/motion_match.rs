//! MotionMatch steering in the graph binary. The C# writer test
//! (`AnimationGraphApiTests`) builds the same graph and must produce the
//! checked-in fixture byte for byte.

use super::*;
use crate::graph::descriptor::{DescriptorCompileError, compile_descriptor};
use crate::graph::node::GraphNode;
use acacia_animation_core::AnimationParameterKind;
use acacia_core::Vector3;

const FIXTURE: &[u8] = include_bytes!("../../../../../tests/fixtures/animation-graph-motion-match.bin");

/// Every MotionMatch field set to a non-default value.
fn steering_graph() -> AnimationGraphDescriptor {
    AnimationGraphDescriptor {
        source_nodes: Vec::new(),
        skeleton_id: asset("skeleton:steering"),
        parameters: vec![
            parameter(
                1,
                "desiredVelocity",
                AnimationParameterKind::Vec3,
                Value::Vec3(Vector3::new(0.0, 0.0, 1.5)),
            ),
            parameter(
                2,
                "desiredFacing",
                AnimationParameterKind::Vec3,
                Value::Vec3(Vector3::UNIT_X),
            ),
        ],
        slots: Vec::new(),
        nodes: vec![AnimationNodeDescriptor::MotionMatch {
            id: AnimationNodeId(1),
            database_id: asset("motion-db:steering"),
            config: AnimationMotionMatchNodeDescriptor {
                pose_weight: 0.8,
                trajectory_weight: 1.3,
                query_rate: 4,
                inertialize_duration: 0.18,
                change_threshold: 0.27,
                async_queries: true,
                desired_velocity_parameter: Some(AnimationParameterId(1)),
                desired_facing_parameter: Some(AnimationParameterId(2)),
                steering_half_life: 0.4,
            },
        }],
        output: AnimationNodeId(1),
    }
}

fn motion_match(graph: &mut AnimationGraphDescriptor) -> &mut AnimationMotionMatchNodeDescriptor {
    let AnimationNodeDescriptor::MotionMatch { config, .. } = &mut graph.nodes[0] else {
        unreachable!();
    };
    config
}

#[test]
fn the_shared_fixture_decodes_and_re_encodes_byte_for_byte() {
    let decoded = decode_animation_graph_descriptor(FIXTURE).expect("decode the shared fixture");

    assert_eq!(decoded, steering_graph());
    assert_eq!(encode_animation_graph_descriptor(&decoded), FIXTURE);
}

#[test]
fn steering_fields_survive_round_trip() {
    for (velocity, facing) in [(None, None), (Some(1), None), (None, Some(2)), (Some(2), Some(1))] {
        let mut graph = steering_graph();
        let config = motion_match(&mut graph);
        config.desired_velocity_parameter = velocity.map(AnimationParameterId);
        config.desired_facing_parameter = facing.map(AnimationParameterId);
        config.steering_half_life = 1.75;

        let decoded = decode_animation_graph_descriptor(&encode_animation_graph_descriptor(&graph))
            .expect("decode encoded motion match");
        assert_eq!(decoded, graph);
    }
}

#[test]
fn steering_parameters_compile_to_vec3_slots() {
    let graph = compile_descriptor(&steering_graph()).expect("compile the steering graph");

    let GraphNode::MotionMatch { config, .. } = &graph.nodes[0] else {
        panic!("{:?}", graph.nodes[0]);
    };
    assert_eq!(config.desired_velocity_param, Some(0));
    assert_eq!(config.desired_facing_param, Some(1));
    assert_eq!(config.steering_half_life, 0.4);
    assert!(config.async_queries);
}

#[test]
fn compilation_rejects_invalid_steering() {
    for half_life in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let mut graph = steering_graph();
        motion_match(&mut graph).steering_half_life = half_life;

        let error = compile_descriptor(&graph).unwrap_err();

        assert!(
            matches!(error, DescriptorCompileError::InvalidNodeInput { node: 1, .. }),
            "{half_life}: {error}"
        );
    }

    let mut graph = steering_graph();
    graph.parameters[1].kind = AnimationParameterKind::Float;
    graph.parameters[1].default_value = Value::from_f32(1.0);
    let error = compile_descriptor(&graph).unwrap_err();
    assert!(
        matches!(
            error,
            DescriptorCompileError::ParameterKindMismatch {
                id: 2,
                expected: AnimationParameterKind::Vec3,
                actual: AnimationParameterKind::Float,
            }
        ),
        "{error}"
    );
}

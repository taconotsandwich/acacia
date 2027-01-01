//! Chain-IK poles and FBIK axis limits in the graph binary. The C# writer test
//! (`AnimationGraphApiTests`) builds the same graph and must produce the
//! checked-in fixture byte for byte.

use super::*;
use crate::graph::descriptor::decode::AnimationGraphDecodeError;
use crate::graph::descriptor::{DescriptorCompileError, compile_descriptor};
use crate::graph::node::{FullBodyIKRootBehavior, GraphNode};
use acacia_animation_core::AnimationParameterKind;
use acacia_core::Vector3;

const FIXTURE: &[u8] = include_bytes!("../../../../../tests/fixtures/animation-graph-ik.bin");

/// A chain with a pole feeding a full-body solve with a free, a locked and a
/// limited axis.
fn ik_graph() -> AnimationGraphDescriptor {
    AnimationGraphDescriptor {
        source_nodes: Vec::new(),
        skeleton_id: asset("skeleton:ik"),
        parameters: vec![
            parameter(
                1,
                "target",
                AnimationParameterKind::Vec3,
                Value::Vec3(Vector3::new(0.5, 1.5, 0.25)),
            ),
            parameter(
                2,
                "pole",
                AnimationParameterKind::Vec3,
                Value::Vec3(Vector3::new(0.0, 1.0, 2.0)),
            ),
            parameter(3, "weight", AnimationParameterKind::Float, Value::from_f32(1.0)),
            parameter(
                4,
                "targetRotation",
                AnimationParameterKind::Vec3,
                Value::Vec3(Vector3::ZERO),
            ),
        ],
        slots: Vec::new(),
        nodes: vec![
            AnimationNodeDescriptor::Clip {
                id: AnimationNodeId(1),
                clip: asset("clip:ik").into(),
                speed_parameter: None,
            },
            AnimationNodeDescriptor::IKChain {
                id: AnimationNodeId(2),
                input: AnimationNodeId(1),
                config: AnimationIKChainNodeDescriptor {
                    bone_chain: vec![1, 2, 3, 4],
                    target_parameter: AnimationParameterId(1),
                    pole_parameter: Some(AnimationParameterId(2)),
                    weight_parameter: AnimationParameterId(3),
                    max_iterations: 12,
                    convergence_threshold: 0.002,
                    soft_reach: 0.25,
                    solver: ChainIKSolver::Ccd,
                },
            },
            AnimationNodeDescriptor::FullBodyIK {
                id: AnimationNodeId(3),
                input: AnimationNodeId(2),
                effectors: vec![AnimationFullBodyIKEffectorDescriptor {
                    bone_index: 4,
                    target_position_parameter: AnimationParameterId(1),
                    target_rotation_parameter: AnimationParameterId(4),
                    position_alpha: 0.9,
                    rotation_alpha: 0.5,
                    strength: 0.75,
                    chain_depth: 3,
                }],
                bone_settings: vec![AnimationFullBodyIKBoneSetting {
                    bone_index: 2,
                    rotation_stiffness: 0.25,
                    position_stiffness: 0.1,
                    preferred_angles: Vec3::new(10.0, 0.0, -5.0),
                    use_preferred_angles: true,
                    x_limit: AnimationAxisLimit::Free,
                    y_limit: AnimationAxisLimit::Locked,
                    z_limit: AnimationAxisLimit::Limited { min: -30.0, max: 45.0 },
                }],
                solver: AnimationFullBodyIKSolverSettings {
                    iterations: 10,
                    mass_multiplier: 1.2,
                    allow_stretch: false,
                    max_angle: 60.0,
                    over_relaxation: 1.1,
                    root_behavior: FullBodyIKRootBehavior::Pinned,
                },
            },
        ],
        output: AnimationNodeId(3),
    }
}

fn z_limit(graph: &mut AnimationGraphDescriptor) -> &mut AnimationAxisLimit {
    let AnimationNodeDescriptor::FullBodyIK { bone_settings, .. } = &mut graph.nodes[2] else {
        unreachable!();
    };
    &mut bone_settings[0].z_limit
}

#[test]
fn the_shared_fixture_decodes_and_re_encodes_byte_for_byte() {
    let decoded = decode_animation_graph_descriptor(FIXTURE).expect("decode the shared fixture");

    assert_eq!(decoded, ik_graph());
    assert_eq!(encode_animation_graph_descriptor(&decoded), FIXTURE);
}

#[test]
fn pole_and_axis_limits_reach_the_runtime_nodes() {
    let graph = compile_descriptor(&ik_graph()).expect("compile the IK graph");

    let GraphNode::IKChain { config, .. } = &graph.nodes[1] else {
        panic!("{:?}", graph.nodes[1]);
    };
    assert_eq!(config.pole_param, Some(1));
    assert_eq!(config.soft_reach, 0.25);
    let GraphNode::FullBodyIK { config, .. } = &graph.nodes[2] else {
        panic!("{:?}", graph.nodes[2]);
    };
    let setting = &config.bone_settings[0];
    assert_eq!(
        [setting.x_limit, setting.y_limit, setting.z_limit],
        [
            AnimationAxisLimit::Free,
            AnimationAxisLimit::Locked,
            AnimationAxisLimit::Limited { min: -30.0, max: 45.0 },
        ]
    );
}

#[test]
fn compilation_rejects_invalid_axis_limits() {
    for (min, max) in [
        (10.0, -10.0),
        (f32::NAN, 5.0),
        (0.0, f32::INFINITY),
        (f32::NEG_INFINITY, 0.0),
    ] {
        let mut graph = ik_graph();
        *z_limit(&mut graph) = AnimationAxisLimit::Limited { min, max };

        let error = compile_descriptor(&graph).unwrap_err();

        assert!(
            matches!(error, DescriptorCompileError::InvalidNodeInput { node: 3, .. }),
            "[{min}, {max}]: {error}"
        );
    }
}

#[test]
fn compilation_rejects_a_pole_that_is_not_vec3() {
    let mut graph = ik_graph();
    let AnimationNodeDescriptor::IKChain { config, .. } = &mut graph.nodes[1] else {
        unreachable!();
    };
    config.pole_parameter = Some(AnimationParameterId(3));

    let error = compile_descriptor(&graph).unwrap_err();

    assert!(
        matches!(
            error,
            DescriptorCompileError::ParameterKindMismatch {
                id: 3,
                expected: AnimationParameterKind::Vec3,
                actual: AnimationParameterKind::Float,
            }
        ),
        "{error}"
    );
}

#[test]
fn compilation_rejects_soft_reach_outside_the_unit_interval() {
    for fraction in [-0.01, 1.01, f32::NAN, f32::INFINITY] {
        let mut descriptor = ik_graph();
        let AnimationNodeDescriptor::IKChain { config, .. } = &mut descriptor.nodes[1] else {
            unreachable!();
        };
        config.soft_reach = fraction;
        assert!(matches!(
            compile_descriptor(&descriptor),
            Err(DescriptorCompileError::InvalidNodeInput { node: 2, .. })
        ));
    }
}

#[test]
fn unknown_axis_limit_tags_fail_to_decode() {
    let locked = encode_animation_graph_descriptor(&ik_graph());
    let mut graph = ik_graph();
    let AnimationNodeDescriptor::FullBodyIK { bone_settings, .. } = &mut graph.nodes[2] else {
        unreachable!();
    };
    bone_settings[0].y_limit = AnimationAxisLimit::Free;
    let free = encode_animation_graph_descriptor(&graph);
    let tag = locked
        .iter()
        .zip(&free)
        .position(|(locked, free)| locked != free)
        .expect("the y-limit tag differs");

    let mut bytes = locked;
    bytes[tag] = 3;

    assert!(matches!(
        decode_animation_graph_descriptor(&bytes),
        Err(AnimationGraphDecodeError::UnknownAxisLimit(3))
    ));
}

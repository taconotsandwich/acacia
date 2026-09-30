use acacia_core::AssetId;
use acacia_graph::{GraphDocument, GraphValue, PortCapacity};
use acacia_loader::{AssetLoader, LoadContext};
use glam::Vec3;

use crate::graph::authoring::AnimationGraphDescriptorKeys as Keys;
use crate::graph::descriptor::{
    AnimationChainIKDescriptor, AnimationConditionDescriptor, AnimationFBIKEffectorDescriptor,
    AnimationGraphLoader, AnimationLookAtDescriptor, AnimationMotionMatchDescriptor,
    AnimationNodeDescriptor, AnimationNodeId, AnimationParameterId, AnimationStateDescriptor,
    AnimationTransitionDescriptor, AnimationTransitionSourceDescriptor,
    AnimationTwoBoneIKDescriptor,
};
use crate::graph::node::{
    AxisLimit, ChainIKSolver, FBIKBoneSetting, FBIKRootBehavior, FBIKSolverSettings,
    FootPlacementConfig,
};

use super::builders::*;
use super::nodes_basic::{asset, play_clip};

#[test]
fn state_machine_round_trips() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let ready = builder.variable("ready", Keys::TYPE_BOOL, Some(GraphValue::Bool(false)));
    let pose = play_clip(&mut builder, asset("idle"), None);
    let machine = builder.node(
        Keys::NODE_STATE_MACHINE,
        Some(Keys::PORT_STATE_MACHINE_POSE),
        &[(Keys::PORT_STATE_MACHINE_STATES_POSE, PortCapacity::Multi)],
        props([
            (
                Keys::PROPERTY_STATES,
                list(vec![map([
                    ("name", GraphValue::String("Idle".to_string())),
                    (
                        "tags",
                        list(vec![GraphValue::String("grounded".to_string())]),
                    ),
                ])]),
            ),
            (
                Keys::PROPERTY_TRANSITIONS,
                list(vec![map([
                    ("source", GraphValue::String("any".to_string())),
                    ("target", GraphValue::String("Idle".to_string())),
                    (
                        "condition",
                        map([
                            ("kind", GraphValue::String("bool".to_string())),
                            ("parameter", variable_value(ready)),
                            ("expected", GraphValue::Bool(true)),
                        ]),
                    ),
                    ("duration", GraphValue::F64(0.2)),
                    ("priority", GraphValue::I64(-2)),
                    ("interruptible", GraphValue::Bool(true)),
                ])]),
            ),
        ]),
    );
    builder.connect(
        &pose,
        &machine,
        Keys::PORT_STATE_MACHINE_STATES_POSE,
        Some(0),
    );
    builder.output(&machine);

    assert_eq!(
        compile_decode(&builder.graph).nodes[1],
        AnimationNodeDescriptor::StateMachine {
            id: AnimationNodeId(2),
            states: vec![AnimationStateDescriptor {
                name: "Idle".to_string(),
                pose: AnimationNodeId(1),
                tags: vec!["grounded".to_string()],
            }],
            transitions: vec![AnimationTransitionDescriptor {
                source: AnimationTransitionSourceDescriptor::Any,
                target: "Idle".to_string(),
                condition: AnimationConditionDescriptor::Bool {
                    parameter: AnimationParameterId(1),
                    expected: true,
                },
                duration: 0.2,
                priority: -2,
                interruptible: true,
            }],
        }
    );
}

#[test]
fn ik_two_bone_round_trips() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let target = builder.variable(
        "target",
        Keys::TYPE_VEC3,
        Some(GraphValue::Vec3([1.0, 2.0, 3.0])),
    );
    let pole = builder.variable(
        "pole",
        Keys::TYPE_VEC3,
        Some(GraphValue::Vec3([0.0, 1.0, 0.0])),
    );
    let weight = builder.variable("weight", Keys::TYPE_FLOAT, Some(GraphValue::F64(1.0)));
    let source = play_clip(&mut builder, asset("clip"), None);
    let node = builder.node(
        Keys::NODE_IK_TWO_BONE,
        Some(Keys::PORT_IK_TWO_BONE_POSE),
        &[(Keys::PORT_IK_TWO_BONE_INPUT, PortCapacity::Single)],
        props([
            (Keys::PROPERTY_ROOT_BONE, GraphValue::U64(2)),
            (Keys::PROPERTY_MID_BONE, GraphValue::U64(3)),
            (Keys::PROPERTY_TIP_BONE, GraphValue::U64(4)),
            (Keys::PROPERTY_TARGET_PARAM, variable_value(target)),
            (Keys::PROPERTY_POLE_PARAM, variable_value(pole)),
            (Keys::PROPERTY_BLEND_WEIGHT, variable_value(weight)),
        ]),
    );
    builder.connect(&source, &node, Keys::PORT_IK_TWO_BONE_INPUT, None);
    builder.output(&node);

    assert_eq!(
        compile_decode(&builder.graph).nodes[1],
        AnimationNodeDescriptor::IKTwoBone {
            id: AnimationNodeId(2),
            input: AnimationNodeId(1),
            config: AnimationTwoBoneIKDescriptor {
                root_bone: 2,
                mid_bone: 3,
                tip_bone: 4,
                target_parameter: AnimationParameterId(1),
                pole_parameter: AnimationParameterId(2),
                weight_parameter: AnimationParameterId(3),
            },
        }
    );
}

#[test]
fn ik_chain_round_trips() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let target = builder.variable(
        "target",
        Keys::TYPE_VEC3,
        Some(GraphValue::Vec3([1.0, 2.0, 3.0])),
    );
    let weight = builder.variable("weight", Keys::TYPE_FLOAT, Some(GraphValue::F64(1.0)));
    let source = play_clip(&mut builder, asset("clip"), None);
    let node = builder.node(
        Keys::NODE_IK_CHAIN,
        Some(Keys::PORT_IK_CHAIN_POSE),
        &[(Keys::PORT_IK_CHAIN_INPUT, PortCapacity::Single)],
        props([
            (
                Keys::PROPERTY_BONE_CHAIN,
                list(vec![GraphValue::U64(2), GraphValue::U64(5)]),
            ),
            (Keys::PROPERTY_TARGET_PARAM, variable_value(target)),
            (Keys::PROPERTY_BLEND_WEIGHT, variable_value(weight)),
            (Keys::PROPERTY_MAX_ITERATIONS, GraphValue::U64(12)),
            (Keys::PROPERTY_CONVERGENCE_THRESHOLD, GraphValue::F64(0.002)),
            (Keys::PROPERTY_SOFT_REACH, GraphValue::F64(0.25)),
            (Keys::PROPERTY_SOLVER, GraphValue::String("CCD".to_string())),
        ]),
    );
    builder.connect(&source, &node, Keys::PORT_IK_CHAIN_INPUT, None);
    builder.output(&node);

    assert_eq!(
        compile_decode(&builder.graph).nodes[1],
        AnimationNodeDescriptor::IKChain {
            id: AnimationNodeId(2),
            input: AnimationNodeId(1),
            config: AnimationChainIKDescriptor {
                bone_chain: vec![2, 5],
                target_parameter: AnimationParameterId(1),
                pole_parameter: None,
                weight_parameter: AnimationParameterId(2),
                max_iterations: 12,
                convergence_threshold: 0.002,
                soft_reach: 0.25,
                solver: ChainIKSolver::CCD,
            },
        }
    );
}

#[test]
fn look_at_round_trips() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let target = builder.variable(
        "look",
        Keys::TYPE_VEC3,
        Some(GraphValue::Vec3([0.0, 1.0, 0.0])),
    );
    let source = play_clip(&mut builder, asset("clip"), None);
    let node = builder.node(
        Keys::NODE_LOOK_AT,
        Some(Keys::PORT_LOOK_AT_POSE),
        &[(Keys::PORT_LOOK_AT_INPUT, PortCapacity::Single)],
        props([
            (
                Keys::PROPERTY_BONE_CHAIN,
                list(vec![GraphValue::U64(1), GraphValue::U64(2)]),
            ),
            (
                Keys::PROPERTY_CHAIN_WEIGHTS,
                list(vec![GraphValue::F64(0.4), GraphValue::F64(0.9)]),
            ),
            (Keys::PROPERTY_TARGET_PARAM, variable_value(target)),
            (Keys::PROPERTY_CLAMP_HORIZONTAL, GraphValue::F64(70.0)),
            (Keys::PROPERTY_CLAMP_VERTICAL, GraphValue::F64(40.0)),
            (Keys::PROPERTY_SPEED, GraphValue::F64(8.0)),
        ]),
    );
    builder.connect(&source, &node, Keys::PORT_LOOK_AT_INPUT, None);
    builder.output(&node);

    assert_eq!(
        compile_decode(&builder.graph).nodes[1],
        AnimationNodeDescriptor::LookAt {
            id: AnimationNodeId(2),
            input: AnimationNodeId(1),
            config: AnimationLookAtDescriptor {
                bone_chain: vec![1, 2],
                chain_weights: vec![0.4, 0.9],
                target_parameter: AnimationParameterId(1),
                clamp_horizontal: 70.0,
                clamp_vertical: 40.0,
                speed: 8.0,
            },
        }
    );
}

fn authored_foot_placement() -> GraphDocument {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let source = play_clip(&mut builder, asset("clip"), None);
    let node = builder.node(
        Keys::NODE_FOOT_PLACEMENT,
        Some(Keys::PORT_FOOT_PLACEMENT_POSE),
        &[(Keys::PORT_FOOT_PLACEMENT_INPUT, PortCapacity::Single)],
        props([
            (Keys::PROPERTY_LEFT_FOOT_BONE, GraphValue::U64(4)),
            (Keys::PROPERTY_RIGHT_FOOT_BONE, GraphValue::U64(8)),
            (
                Keys::PROPERTY_LEFT_IK_CHAIN,
                list(vec![
                    GraphValue::U64(2),
                    GraphValue::U64(3),
                    GraphValue::U64(4),
                ]),
            ),
            (
                Keys::PROPERTY_RIGHT_IK_CHAIN,
                list(vec![
                    GraphValue::U64(6),
                    GraphValue::U64(7),
                    GraphValue::U64(8),
                ]),
            ),
            (Keys::PROPERTY_HIP_BONE, GraphValue::U64(1)),
            (Keys::PROPERTY_RAYCAST_HEIGHT, GraphValue::F64(1.25)),
            (Keys::PROPERTY_RAYCAST_DISTANCE, GraphValue::F64(2.5)),
            (Keys::PROPERTY_FOOT_OFFSET, GraphValue::F64(0.08)),
            (Keys::PROPERTY_HIP_ADJUSTMENT_SPEED, GraphValue::F64(6.0)),
            (Keys::PROPERTY_MAX_CORRECTION, GraphValue::F64(0.4)),
        ]),
    );
    builder.connect(&source, &node, Keys::PORT_FOOT_PLACEMENT_INPUT, None);
    builder.output(&node);
    builder.graph
}

#[test]
fn foot_placement_round_trips() {
    assert_eq!(
        compile_decode(&authored_foot_placement()).nodes[1],
        AnimationNodeDescriptor::FootPlacement {
            id: AnimationNodeId(2),
            input: AnimationNodeId(1),
            config: FootPlacementConfig {
                left_foot_bone: 4,
                right_foot_bone: 8,
                left_ik_chain: [2, 3, 4],
                right_ik_chain: [6, 7, 8],
                hip_bone: 1,
                raycast_height: 1.25,
                raycast_distance: 2.5,
                foot_offset: 0.08,
                hip_adjustment_speed: 6.0,
                max_correction: 0.4,
            },
        }
    );
}

#[test]
fn authored_foot_placement_compiles_without_physics_but_loads_only_with_it() {
    let output = compile(&authored_foot_placement()).expect("compile authored foot placement");

    let loaded = AnimationGraphLoader.load(&output.bytes, &mut LoadContext::new(AssetId::new()));

    #[cfg(feature = "physics")]
    loaded.expect("load authored foot placement");
    #[cfg(not(feature = "physics"))]
    assert_eq!(
        loaded.err().map(|error| error.to_string()).as_deref(),
        Some(
            "deserialization error: FootPlacement node 2 needs acacia-animation3d built with \
             the `physics` feature"
        )
    );
}

#[test]
fn full_body_ik_round_trips() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let position = builder.variable(
        "position",
        Keys::TYPE_VEC3,
        Some(GraphValue::Vec3([0.0, 1.0, 0.0])),
    );
    let rotation = builder.variable(
        "rotation",
        Keys::TYPE_VEC3,
        Some(GraphValue::Vec3([0.0, 0.0, 0.0])),
    );
    let source = play_clip(&mut builder, asset("clip"), None);
    let node = builder.node(
        Keys::NODE_FULL_BODY_IK,
        Some(Keys::PORT_FULL_BODY_IK_POSE),
        &[(Keys::PORT_FULL_BODY_IK_INPUT, PortCapacity::Single)],
        props([
            (
                Keys::PROPERTY_EFFECTORS,
                list(vec![map([
                    ("bone_index", GraphValue::U64(9)),
                    ("target_position_param", variable_value(position)),
                    ("target_rotation_param", variable_value(rotation)),
                    ("position_alpha", GraphValue::F64(0.8)),
                    ("rotation_alpha", GraphValue::F64(0.6)),
                    ("strength", GraphValue::F64(0.75)),
                    ("chain_depth", GraphValue::U64(4)),
                ])]),
            ),
            (
                Keys::PROPERTY_BONE_SETTINGS,
                list(vec![map([
                    ("bone_index", GraphValue::U64(3)),
                    ("rotation_stiffness", GraphValue::F64(0.2)),
                    ("position_stiffness", GraphValue::F64(0.35)),
                    ("preferred_angles", GraphValue::Vec3([1.0, 2.0, 3.0])),
                    ("use_preferred_angles", GraphValue::Bool(true)),
                ])]),
            ),
            (Keys::PROPERTY_ITERATIONS, GraphValue::U64(14)),
            (Keys::PROPERTY_MASS_MULTIPLIER, GraphValue::F64(1.2)),
            (Keys::PROPERTY_ALLOW_STRETCH, GraphValue::Bool(true)),
            (Keys::PROPERTY_MAX_ANGLE, GraphValue::F64(50.0)),
            (Keys::PROPERTY_OVER_RELAXATION, GraphValue::F64(1.1)),
            (
                Keys::PROPERTY_ROOT_BEHAVIOR,
                GraphValue::String("Pinned".to_string()),
            ),
        ]),
    );
    builder.connect(&source, &node, Keys::PORT_FULL_BODY_IK_INPUT, None);
    builder.output(&node);

    assert_eq!(
        compile_decode(&builder.graph).nodes[1],
        AnimationNodeDescriptor::FullBodyIK {
            id: AnimationNodeId(2),
            input: AnimationNodeId(1),
            effectors: vec![AnimationFBIKEffectorDescriptor {
                bone_index: 9,
                target_position_parameter: AnimationParameterId(1),
                target_rotation_parameter: AnimationParameterId(2),
                position_alpha: 0.8,
                rotation_alpha: 0.6,
                strength: 0.75,
                chain_depth: 4,
            }],
            bone_settings: vec![FBIKBoneSetting {
                bone_index: 3,
                rotation_stiffness: 0.2,
                position_stiffness: 0.35,
                preferred_angles: Vec3::new(1.0, 2.0, 3.0),
                use_preferred_angles: true,
                x_limit: AxisLimit::Free,
                y_limit: AxisLimit::Free,
                z_limit: AxisLimit::Free,
            }],
            solver: FBIKSolverSettings {
                iterations: 14,
                mass_multiplier: 1.2,
                allow_stretch: true,
                max_angle: 50.0,
                over_relaxation: 1.1,
                root_behavior: FBIKRootBehavior::Pinned,
            },
        }
    );
}

#[test]
fn motion_match_round_trips() {
    let database = asset("motion-database");
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let velocity = builder.variable(
        "desiredVelocity",
        Keys::TYPE_VEC3,
        Some(GraphValue::Vec3([0.0, 0.0, 1.5])),
    );
    let facing = builder.variable(
        "desiredFacing",
        Keys::TYPE_VEC3,
        Some(GraphValue::Vec3([1.0, 0.0, 0.0])),
    );
    let node = builder.node(
        Keys::NODE_MOTION_MATCH,
        Some(Keys::PORT_MOTION_MATCH_POSE),
        &[],
        props([
            (Keys::PROPERTY_DATABASE, asset_value(database)),
            (Keys::PROPERTY_POSE_WEIGHT, GraphValue::F64(0.8)),
            (Keys::PROPERTY_TRAJECTORY_WEIGHT, GraphValue::F64(1.3)),
            (Keys::PROPERTY_QUERY_RATE, GraphValue::U64(4)),
            (Keys::PROPERTY_INERTIALIZE_DURATION, GraphValue::F64(0.18)),
            (Keys::PROPERTY_CHANGE_THRESHOLD, GraphValue::F64(0.27)),
            (Keys::PROPERTY_ASYNC_QUERIES, GraphValue::Bool(true)),
            (
                Keys::PROPERTY_DESIRED_VELOCITY_PARAM,
                variable_value(velocity),
            ),
            (Keys::PROPERTY_DESIRED_FACING_PARAM, variable_value(facing)),
            (Keys::PROPERTY_STEERING_HALF_LIFE, GraphValue::F64(0.4)),
        ]),
    );
    builder.output(&node);

    assert_eq!(
        compile_decode(&builder.graph).nodes[0],
        AnimationNodeDescriptor::MotionMatch {
            id: AnimationNodeId(1),
            database_id: database,
            config: AnimationMotionMatchDescriptor {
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
        }
    );
}

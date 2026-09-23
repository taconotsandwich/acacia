use acacia_core::AssetId;
use glam::Vec3;

use super::*;
use crate::graph::descriptor::{
    AnimationBlendSpace1DEntry, AnimationBlendSpace2DEntry, AnimationChainIKDescriptor,
    AnimationFBIKEffectorDescriptor, AnimationLookAtDescriptor, AnimationMotionMatchDescriptor,
    AnimationSlotDescriptor, AnimationSlotId, AnimationStateDescriptor,
    AnimationTwoBoneIKDescriptor, decode_animation_graph_descriptor,
};
use crate::graph::node::{AxisLimit, FBIKBoneSetting, FBIKSolverSettings, FootPlacementConfig};

mod motion_match;

fn asset(name: &str) -> AssetId {
    AssetId::from_stable_name(name)
}

fn parameter(
    id: u32,
    name: &str,
    default_value: AnimationParameterDefault,
) -> AnimationParameterDescriptor {
    AnimationParameterDescriptor {
        id: AnimationParameterId(id),
        name: name.to_string(),
        default_value,
    }
}

fn parameters() -> Vec<AnimationParameterDescriptor> {
    vec![
        parameter(1, "speed", AnimationParameterDefault::Float(1.25)),
        parameter(2, "grounded", AnimationParameterDefault::Bool(true)),
        parameter(3, "stance", AnimationParameterDefault::Int(-2)),
        parameter(4, "jump", AnimationParameterDefault::Trigger),
        parameter(
            5,
            "target",
            AnimationParameterDefault::Vec3(Vec3::new(1.0, 2.0, 3.0)),
        ),
    ]
}

fn slots() -> Vec<AnimationSlotDescriptor> {
    vec![
        AnimationSlotDescriptor {
            id: AnimationSlotId(1),
            name: "UpperBody".to_string(),
        },
        AnimationSlotDescriptor {
            id: AnimationSlotId(2),
            name: "FullBody".to_string(),
        },
    ]
}

fn descriptor(nodes: Vec<AnimationNodeDescriptor>) -> AnimationGraphDescriptor {
    let output = nodes
        .last()
        .map(AnimationNodeDescriptor::id)
        .unwrap_or(AnimationNodeId(99));
    AnimationGraphDescriptor {
        skeleton_id: asset("skeleton:test"),
        parameters: parameters(),
        slots: slots(),
        nodes,
        output,
    }
}

fn assert_round_trip(nodes: Vec<AnimationNodeDescriptor>) {
    let descriptor = descriptor(nodes);
    let bytes = encode_animation_graph_descriptor(&descriptor);
    let decoded = decode_animation_graph_descriptor(&bytes).expect("decode encoded descriptor");
    assert_eq!(decoded, descriptor);
}

fn clip_node() -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::Clip {
        id: AnimationNodeId(1),
        clip: (asset("clip:run")).into(),
        speed_parameter: Some(AnimationParameterId(1)),
    }
}

fn rest_pose_node() -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::RestPose {
        id: AnimationNodeId(18),
    }
}

fn blend_node() -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::Blend {
        id: AnimationNodeId(2),
        a: AnimationNodeId(20),
        b: AnimationNodeId(21),
        alpha_parameter: AnimationParameterId(1),
    }
}

fn blend_space_1d_node() -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::BlendSpace1D {
        id: AnimationNodeId(3),
        parameter: AnimationParameterId(1),
        entries: vec![
            AnimationBlendSpace1DEntry {
                position: -1.0,
                clip: (asset("clip:left")).into(),
            },
            AnimationBlendSpace1DEntry {
                position: 0.25,
                clip: (asset("clip:center")).into(),
            },
            AnimationBlendSpace1DEntry {
                position: 2.0,
                clip: (asset("clip:right")).into(),
            },
        ],
    }
}

fn blend_space_2d_node() -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::BlendSpace2D {
        id: AnimationNodeId(4),
        x_parameter: AnimationParameterId(1),
        y_parameter: AnimationParameterId(3),
        entries: vec![
            AnimationBlendSpace2DEntry {
                position: [-1.0, 0.5],
                clip: (asset("clip:back-left")).into(),
            },
            AnimationBlendSpace2DEntry {
                position: [0.0, 0.0],
                clip: (asset("clip:idle")).into(),
            },
            AnimationBlendSpace2DEntry {
                position: [1.5, -0.75],
                clip: (asset("clip:forward-right")).into(),
            },
        ],
    }
}

fn additive_blend_node() -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::AdditiveBlend {
        id: AnimationNodeId(5),
        base: AnimationNodeId(22),
        additive: AnimationNodeId(23),
        alpha_parameter: AnimationParameterId(1),
    }
}

fn layer_blend_node(id: u32, mask: Option<BoneMask>) -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::LayerBlend {
        id: AnimationNodeId(id),
        base: AnimationNodeId(24),
        overlay: AnimationNodeId(25),
        mask,
        alpha_parameter: AnimationParameterId(1),
    }
}

fn state_machine_node() -> AnimationNodeDescriptor {
    let condition = AnimationConditionDescriptor::And(vec![
        AnimationConditionDescriptor::Bool {
            parameter: AnimationParameterId(2),
            expected: true,
        },
        AnimationConditionDescriptor::Float {
            parameter: AnimationParameterId(1),
            op: AnimationCompareOp::GreaterOrEqual,
            threshold: 0.75,
        },
        AnimationConditionDescriptor::Or(vec![
            AnimationConditionDescriptor::Int {
                parameter: AnimationParameterId(3),
                op: AnimationCompareOp::NotEqual,
                threshold: 4,
            },
            AnimationConditionDescriptor::Trigger {
                parameter: AnimationParameterId(4),
            },
            AnimationConditionDescriptor::Not(Box::new(AnimationConditionDescriptor::ClipEnded)),
        ]),
    ]);
    AnimationNodeDescriptor::StateMachine {
        id: AnimationNodeId(7),
        states: vec![
            AnimationStateDescriptor {
                name: "Grounded".to_string(),
                pose: AnimationNodeId(26),
                tags: vec!["Locomotion".to_string(), "Stable".to_string()],
            },
            AnimationStateDescriptor {
                name: "Airborne".to_string(),
                pose: AnimationNodeId(27),
                tags: vec!["Air".to_string()],
            },
        ],
        transitions: vec![
            AnimationTransitionDescriptor {
                source: AnimationTransitionSourceDescriptor::State("Grounded".to_string()),
                target: "Airborne".to_string(),
                condition,
                duration: 0.15,
                priority: -3,
                interruptible: true,
            },
            AnimationTransitionDescriptor {
                source: AnimationTransitionSourceDescriptor::Any,
                target: "Grounded".to_string(),
                condition: AnimationConditionDescriptor::ClipEnded,
                duration: 0.3,
                priority: 9,
                interruptible: false,
            },
        ],
    }
}

fn select_node() -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::Select {
        id: AnimationNodeId(8),
        condition_parameter: AnimationParameterId(3),
        branches: vec![
            AnimationNodeId(28),
            AnimationNodeId(29),
            AnimationNodeId(30),
        ],
    }
}

fn mirror_node() -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::Mirror {
        id: AnimationNodeId(9),
        input: AnimationNodeId(31),
        mirror_map_id: asset("mirror:humanoid"),
    }
}

fn inertialize_node() -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::Inertialize {
        id: AnimationNodeId(10),
        input: AnimationNodeId(32),
        duration: 0.42,
    }
}

fn two_bone_ik_node() -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::IKTwoBone {
        id: AnimationNodeId(11),
        input: AnimationNodeId(33),
        config: AnimationTwoBoneIKDescriptor {
            root_bone: 2,
            mid_bone: 5,
            tip_bone: 8,
            target_parameter: AnimationParameterId(5),
            pole_parameter: AnimationParameterId(5),
            weight_parameter: AnimationParameterId(1),
        },
    }
}

fn chain_ik_node() -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::IKChain {
        id: AnimationNodeId(12),
        input: AnimationNodeId(34),
        config: AnimationChainIKDescriptor {
            bone_chain: vec![1, 3, 6, 10],
            target_parameter: AnimationParameterId(5),
            pole_parameter: None,
            weight_parameter: AnimationParameterId(1),
            max_iterations: 23,
            convergence_threshold: 0.0025,
            solver: ChainIKSolver::FABRIK,
        },
    }
}

fn look_at_node() -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::LookAt {
        id: AnimationNodeId(13),
        input: AnimationNodeId(35),
        config: AnimationLookAtDescriptor {
            bone_chain: vec![4, 7, 9],
            chain_weights: vec![0.2, 0.35, 0.8],
            target_parameter: AnimationParameterId(5),
            clamp_horizontal: 1.25,
            clamp_vertical: 0.8,
            speed: 6.5,
        },
    }
}

fn foot_placement_node() -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::FootPlacement {
        id: AnimationNodeId(14),
        input: AnimationNodeId(36),
        config: FootPlacementConfig {
            left_foot_bone: 12,
            right_foot_bone: 18,
            left_ik_chain: [10, 11, 12],
            right_ik_chain: [16, 17, 18],
            hip_bone: 3,
            raycast_height: 1.1,
            raycast_distance: 2.2,
            foot_offset: -0.08,
            hip_adjustment_speed: 7.5,
            max_correction: 0.45,
        },
    }
}

fn full_body_ik_node() -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::FullBodyIK {
        id: AnimationNodeId(15),
        input: AnimationNodeId(37),
        effectors: vec![
            AnimationFBIKEffectorDescriptor {
                bone_index: 8,
                target_position_parameter: AnimationParameterId(5),
                target_rotation_parameter: AnimationParameterId(5),
                position_alpha: 0.9,
                rotation_alpha: 0.65,
                strength: 0.8,
                chain_depth: 4,
            },
            AnimationFBIKEffectorDescriptor {
                bone_index: 15,
                target_position_parameter: AnimationParameterId(5),
                target_rotation_parameter: AnimationParameterId(5),
                position_alpha: 0.55,
                rotation_alpha: 0.3,
                strength: 0.7,
                chain_depth: 6,
            },
        ],
        bone_settings: vec![
            FBIKBoneSetting {
                bone_index: 2,
                rotation_stiffness: 0.15,
                position_stiffness: 0.25,
                preferred_angles: Vec3::new(10.0, -5.0, 3.0),
                use_preferred_angles: true,
                x_limit: AxisLimit::Free,
                y_limit: AxisLimit::Free,
                z_limit: AxisLimit::Free,
            },
            FBIKBoneSetting {
                bone_index: 11,
                rotation_stiffness: 0.7,
                position_stiffness: 0.45,
                preferred_angles: Vec3::new(-8.0, 12.0, 1.5),
                use_preferred_angles: false,
                x_limit: AxisLimit::Free,
                y_limit: AxisLimit::Free,
                z_limit: AxisLimit::Free,
            },
        ],
        solver: FBIKSolverSettings {
            iterations: 14,
            mass_multiplier: 1.4,
            allow_stretch: true,
            max_angle: 0.9,
            over_relaxation: 1.15,
            root_behavior: FBIKRootBehavior::Pinned,
        },
    }
}

fn motion_match_node() -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::MotionMatch {
        id: AnimationNodeId(16),
        database_id: asset("motion-db:hero"),
        config: AnimationMotionMatchDescriptor {
            pose_weight: 0.8,
            trajectory_weight: 1.3,
            query_rate: 4,
            inertialize_duration: 0.18,
            change_threshold: 0.27,
            async_queries: true,
            desired_velocity_parameter: Some(AnimationParameterId(5)),
            desired_facing_parameter: None,
            steering_half_life: 0.42,
        },
    }
}

fn montage_slot_node(id: u32, mask: Option<BoneMask>) -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::MontageSlot {
        id: AnimationNodeId(id),
        slot: AnimationSlotId(1),
        source: AnimationNodeId(38),
        mask,
    }
}

macro_rules! round_trip_node_test {
    ($name:ident, $node:expr) => {
        #[test]
        fn $name() {
            assert_round_trip(vec![$node]);
        }
    };
}

round_trip_node_test!(clip_round_trips, clip_node());
round_trip_node_test!(rest_pose_round_trips, rest_pose_node());
round_trip_node_test!(blend_round_trips, blend_node());
round_trip_node_test!(blend_space_1d_round_trips, blend_space_1d_node());
round_trip_node_test!(blend_space_2d_round_trips, blend_space_2d_node());
round_trip_node_test!(additive_blend_round_trips, additive_blend_node());
round_trip_node_test!(state_machine_round_trips, state_machine_node());
round_trip_node_test!(select_round_trips, select_node());
round_trip_node_test!(mirror_round_trips, mirror_node());
round_trip_node_test!(inertialize_round_trips, inertialize_node());
round_trip_node_test!(two_bone_ik_round_trips, two_bone_ik_node());
round_trip_node_test!(chain_ik_round_trips, chain_ik_node());
round_trip_node_test!(look_at_round_trips, look_at_node());
round_trip_node_test!(foot_placement_round_trips, foot_placement_node());
round_trip_node_test!(full_body_ik_round_trips, full_body_ik_node());
round_trip_node_test!(motion_match_round_trips, motion_match_node());

#[test]
fn layer_blend_round_trips_with_and_without_bone_mask() {
    assert_round_trip(vec![
        layer_blend_node(
            6,
            Some(BoneMask {
                weights: vec![0.0, 0.3, 0.75, 1.0],
            }),
        ),
        layer_blend_node(106, None),
    ]);
}

#[test]
fn montage_slot_round_trips_with_and_without_bone_mask() {
    assert_round_trip(vec![
        montage_slot_node(
            17,
            Some(BoneMask {
                weights: vec![1.0, 0.8, 0.4, 0.0],
            }),
        ),
        montage_slot_node(117, None),
    ]);
}

macro_rules! parameter_round_trip_test {
    ($name:ident, $default:expr) => {
        #[test]
        fn $name() {
            let graph = AnimationGraphDescriptor {
                skeleton_id: asset("skeleton:parameters"),
                parameters: vec![parameter(42, "authored_parameter", $default)],
                slots: slots(),
                nodes: vec![clip_node()],
                output: AnimationNodeId(1),
            };
            let decoded =
                decode_animation_graph_descriptor(&encode_animation_graph_descriptor(&graph))
                    .expect("decode encoded parameter");
            assert_eq!(decoded, graph);
        }
    };
}

parameter_round_trip_test!(
    float_parameter_default_round_trips,
    AnimationParameterDefault::Float(-3.5)
);
parameter_round_trip_test!(
    bool_parameter_default_round_trips,
    AnimationParameterDefault::Bool(false)
);
parameter_round_trip_test!(
    int_parameter_default_round_trips,
    AnimationParameterDefault::Int(-123_456)
);
parameter_round_trip_test!(
    trigger_parameter_default_round_trips,
    AnimationParameterDefault::Trigger
);
parameter_round_trip_test!(
    vec3_parameter_default_round_trips,
    AnimationParameterDefault::Vec3(Vec3::new(-1.0, 2.5, 9.0))
);

#[test]
fn all_eighteen_node_kinds_round_trip_together() {
    assert_round_trip(vec![
        clip_node(),
        blend_node(),
        blend_space_1d_node(),
        blend_space_2d_node(),
        additive_blend_node(),
        layer_blend_node(
            6,
            Some(BoneMask {
                weights: vec![0.2, 0.6, 1.0],
            }),
        ),
        state_machine_node(),
        select_node(),
        mirror_node(),
        inertialize_node(),
        two_bone_ik_node(),
        chain_ik_node(),
        look_at_node(),
        foot_placement_node(),
        full_body_ik_node(),
        motion_match_node(),
        montage_slot_node(17, None),
        rest_pose_node(),
    ]);
}

#[test]
fn encoded_descriptor_starts_with_acag_magic_and_version_one() {
    let bytes = encode_animation_graph_descriptor(&descriptor(vec![clip_node()]));
    assert_eq!(&bytes[..6], b"ACAG\x01\x00");
}

#[test]
fn retargeted_clip_reference_round_trips_and_declares_map_dependencies() {
    let source =
        crate::ClipSource::retargeted(asset("clip:source"), asset("retarget:source-target"));
    let graph = descriptor(vec![AnimationNodeDescriptor::Clip {
        id: AnimationNodeId(1),
        clip: source,
        speed_parameter: None,
    }]);
    let bytes = encode_animation_graph_descriptor(&graph);
    assert_eq!(decode_animation_graph_descriptor(&bytes).unwrap(), graph);
    let dependencies = crate::graph::descriptor::asset::referenced_assets(&graph);
    assert!(dependencies.contains(&source.clip_id));
    assert!(dependencies.contains(&source.retarget_map.unwrap()));
    let compiled = crate::graph::descriptor::compile_descriptor(&graph).unwrap();
    assert!(
        matches!(compiled.nodes[0], crate::graph::node::GraphNode::SampleClip { clip, .. } if clip == source)
    );
}

#[test]
fn assigned_empty_retarget_maps_fail_graph_compilation() {
    let graph = descriptor(vec![AnimationNodeDescriptor::Clip {
        id: AnimationNodeId(1),
        clip: crate::ClipSource::retargeted(asset("clip:source"), AssetId::NIL),
        speed_parameter: None,
    }]);
    let error = crate::graph::descriptor::compile_descriptor(&graph).unwrap_err();
    assert!(error.to_string().contains("empty"));
}

#[test]
fn ik_chain_pole_parameter_does_not_survive_v1_round_trip() {
    let mut graph = descriptor(vec![chain_ik_node()]);
    let mut expected = graph.clone();
    let AnimationNodeDescriptor::IKChain { config, .. } = &mut graph.nodes[0] else {
        unreachable!();
    };
    config.pole_parameter = Some(AnimationParameterId(5));
    let AnimationNodeDescriptor::IKChain { config, .. } = &mut expected.nodes[0] else {
        unreachable!();
    };
    config.pole_parameter = None;

    let decoded = decode_animation_graph_descriptor(&encode_animation_graph_descriptor(&graph))
        .expect("decode encoded IK chain");
    assert_eq!(decoded, expected);
}

#[test]
fn full_body_ik_axis_limits_do_not_survive_v1_round_trip() {
    let mut graph = descriptor(vec![full_body_ik_node()]);
    let mut expected = graph.clone();
    let AnimationNodeDescriptor::FullBodyIK { bone_settings, .. } = &mut graph.nodes[0] else {
        unreachable!();
    };
    bone_settings[0].x_limit = AxisLimit::Limited {
        min: -35.0,
        max: 50.0,
    };
    bone_settings[0].y_limit = AxisLimit::Locked;
    bone_settings[0].z_limit = AxisLimit::Limited {
        min: -10.0,
        max: 15.0,
    };
    let AnimationNodeDescriptor::FullBodyIK { bone_settings, .. } = &mut expected.nodes[0] else {
        unreachable!();
    };
    bone_settings[0].x_limit = AxisLimit::Free;
    bone_settings[0].y_limit = AxisLimit::Free;
    bone_settings[0].z_limit = AxisLimit::Free;

    let decoded = decode_animation_graph_descriptor(&encode_animation_graph_descriptor(&graph))
        .expect("decode encoded full-body IK");
    assert_eq!(decoded, expected);
}

#[test]
fn motion_match_async_queries_survive_round_trip() {
    for async_queries in [true, false] {
        let mut graph = descriptor(vec![motion_match_node()]);
        let AnimationNodeDescriptor::MotionMatch { config, .. } = &mut graph.nodes[0] else {
            unreachable!();
        };
        config.async_queries = async_queries;

        let decoded = decode_animation_graph_descriptor(&encode_animation_graph_descriptor(&graph))
            .expect("decode encoded motion match");
        assert_eq!(decoded, graph);
    }
}

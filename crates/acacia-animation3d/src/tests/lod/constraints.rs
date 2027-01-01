use super::*;
use crate::graph::node::{
    AnimationFootPlacementSettings, AnimationFullBodyIKEffector, AnimationFullBodyIKSolverSettings, ChainIKConfig,
    ChainIKSolver, FullBodyIKConfig, FullBodyIKRootBehavior, LookAtConfig, TwoBoneIKConfig,
};
use glam::Quat;

fn constraint_graph(node: GraphNode, state_size: u32) -> AnimationGraph3D {
    let mut parameter_layout = ParameterLayout::default();
    *acacia_animation_core::engine::parameter_layout_float_names_mut(&mut parameter_layout) =
        HashMap::from([("weight".into(), 0)]);
    *acacia_animation_core::engine::parameter_layout_float_defaults_mut(&mut parameter_layout) = vec![1.0];
    *acacia_animation_core::engine::parameter_layout_vec3_names_mut(&mut parameter_layout) =
        HashMap::from([("target".into(), 0), ("pole".into(), 1)]);
    *acacia_animation_core::engine::parameter_layout_vec3_defaults_mut(&mut parameter_layout) =
        vec![Vec3::new(2.0, 2.5, 2.0), Vec3::Z];
    AnimationGraph3D {
        skeleton_id: AssetId::NIL,
        nodes: vec![GraphNode::RestPose { out: 0 }, node, GraphNode::Output { input: 1 }],
        parameter_layout,
        clip_references: Vec::new(),
        max_concurrent_poses: 2,
        state_size,
        state_metadata: Vec::new(),
    }
}

fn run_constraint(skeleton: &Skeleton3D, graph: &AnimationGraph3D, lod: u8) -> (Animator3D, PoseOutput) {
    let mut animator = Animator3D::new(AssetId::new(), graph.state_size, &graph.parameter_layout);
    animator.lod_level = lod;
    let (pose, _) = evaluate(
        &Arc::new(skeleton.clone()),
        graph,
        &mut animator,
        &mut Default::default(),
        None,
    );
    (animator, pose)
}

#[test]
fn look_at_chain_the_level_omits_keeps_full_detail_state_and_pose() {
    let skeleton = skeleton();
    let graph = constraint_graph(
        GraphNode::LookAt {
            input: 0,
            out: 1,
            state_offset: 0,
            config: LookAtConfig {
                bone_chain: vec![4, 3],
                chain_weights: vec![0.9, 0.35],
                target_param: 0,
                clamp_horizontal: 60_f32.to_radians(),
                clamp_vertical: 45_f32.to_radians(),
                speed: 10.0,
            },
        },
        32,
    );
    let (full, full_pose) = run_constraint(&skeleton, &graph, 0);
    // Level 1 requires only the head; the chain's finger comes from the node.
    let (compact, compact_pose) = run_constraint(&skeleton, &graph, 1);
    assert_eq!(compact.graph_instance.state, full.graph_instance.state);
    for bone in [3, 4] {
        assert!(
            compact_pose.local_transforms[bone]
                .rotation
                .abs_diff_eq(full_pose.local_transforms[bone].rotation, 1e-6)
        );
        assert_ne!(
            compact_pose.local_transforms[bone].rotation,
            skeleton.rest_pose[bone].rotation
        );
    }
}

#[test]
fn ik_chains_the_level_omits_solve_as_at_full_detail() {
    let skeleton = skeleton();
    for solver in [None, Some(ChainIKSolver::Ccd), Some(ChainIKSolver::Fabrik)] {
        let node = if let Some(solver) = solver {
            GraphNode::IKChain {
                input: 0,
                out: 1,
                config: ChainIKConfig {
                    bone_chain: vec![0, 1, 3],
                    target_param: 0,
                    pole_param: Some(1),
                    blend_weight: 0,
                    max_iterations: 4,
                    convergence_threshold: 0.01,
                    soft_reach: 0.0,
                    solver,
                },
            }
        } else {
            GraphNode::IKTwoBone {
                input: 0,
                out: 1,
                config: TwoBoneIKConfig {
                    root_bone: 0,
                    mid_bone: 1,
                    tip_bone: 3,
                    target_param: 0,
                    pole_param: 1,
                    blend_weight: 0,
                },
            }
        };
        let graph = constraint_graph(node, 0);
        let (_, full) = run_constraint(&skeleton, &graph, 0);
        // Level 1 requires the chain's tip; level 2 requires none of it.
        for lod in [1, 2] {
            let (_, compact) = run_constraint(&skeleton, &graph, lod);
            for bone in [0, 1, 3] {
                assert!(
                    compact.local_transforms[bone]
                        .rotation
                        .abs_diff_eq(full.local_transforms[bone].rotation, 1e-6),
                    "{solver:?} at level {lod}, bone {bone}"
                );
            }
        }
    }
}

#[test]
fn full_body_effector_the_level_omits_solves_as_at_full_detail() {
    let skeleton = skeleton();
    let solver = AnimationFullBodyIKSolverSettings {
        iterations: 10,
        mass_multiplier: 1.0,
        allow_stretch: false,
        max_angle: std::f32::consts::PI,
        over_relaxation: 1.0,
        root_behavior: FullBodyIKRootBehavior::Pinned,
    };
    // The effector's chain starts at the root, so the whole body turns.
    let effector = AnimationFullBodyIKEffector {
        bone_index: 2,
        target_position_param: 0,
        target_rotation_param: 1,
        position_alpha: 1.0,
        rotation_alpha: 0.0,
        strength: 1.0,
        chain_depth: 1,
    };
    let graph = constraint_graph(
        GraphNode::FullBodyIK {
            input: 0,
            out: 1,
            config: FullBodyIKConfig {
                effectors: vec![effector],
                bone_settings: Vec::new(),
                solver,
            },
        },
        0,
    );
    let (_, full) = run_constraint(&skeleton, &graph, 0);
    assert_ne!(full.local_transforms[0].rotation, skeleton.rest_pose[0].rotation);
    // Level 1 requires the head but not the effector.
    let (_, compact) = run_constraint(&skeleton, &graph, 1);
    for bone in 0..4 {
        assert!(
            near(&compact.local_transforms[bone], &full.local_transforms[bone]),
            "bone {bone}: {:?} at full detail, {:?} at level 1",
            full.local_transforms[bone],
            compact.local_transforms[bone]
        );
    }
    assert_eq!(compact.local_transforms[4], skeleton.rest_pose[4]);
}

#[test]
fn foot_placement_keeps_its_feet_chains_and_hip() {
    let names = [
        "root", "hip", "l_foot", "r_foot", "l_thigh", "l_shin", "l_ankle", "r_thigh", "r_shin", "r_ankle", "tail",
    ];
    let mut skeleton = Skeleton3D::new(
        names.map(str::to_owned).to_vec(),
        vec![-1, 0, 0, 0, 0, 4, 5, 0, 7, 8, 0],
        vec![BoneTransform::IDENTITY; names.len()],
        vec![Mat4::IDENTITY; names.len()],
    );
    skeleton.bone_lods = vec![BoneLodLevel {
        required_bones: Vec::new(),
    }];
    let graph = constraint_graph(
        GraphNode::FootPlacement {
            input: 0,
            out: 1,
            state_offset: 0,
            config: AnimationFootPlacementSettings {
                left_foot_bone: 2,
                right_foot_bone: 3,
                left_ik_chain: [4, 5, 6],
                right_ik_chain: [7, 8, 9],
                hip_bone: 1,
                raycast_height: 1.0,
                raycast_distance: 2.0,
                foot_offset: 0.0,
                hip_adjustment_speed: 10.0,
                max_correction: 0.5,
            },
        },
        16,
    );
    let mut animator = Animator3D::new(AssetId::new(), graph.state_size, &graph.parameter_layout);
    animator.lod_level = 1;
    let mut scratch = AnimationEntityEvaluationScratch::default();
    evaluate(&Arc::new(skeleton), &graph, &mut animator, &mut scratch, None);
    assert_eq!(bound_bones(&scratch), (0..10).collect::<Vec<_>>());
}

#[test]
fn fabrik_chain_node_reaches_a_general_target() {
    let skeleton = skeleton();
    // The C# builder's default solver, iterations and threshold.
    let graph = constraint_graph(
        GraphNode::IKChain {
            input: 0,
            out: 1,
            config: ChainIKConfig {
                bone_chain: vec![0, 1, 3],
                target_param: 0,
                pole_param: None,
                blend_weight: 0,
                max_iterations: 10,
                convergence_threshold: 0.001,
                soft_reach: 0.0,
                solver: ChainIKSolver::Fabrik,
            },
        },
        0,
    );

    let (_, pose) = run_constraint(&skeleton, &graph, 0);

    // The head hangs from the branch, which hangs from the root.
    let head = [0, 1, 3]
        .map(|bone| pose.local_transforms[bone].to_mat4())
        .into_iter()
        .fold(Mat4::IDENTITY, |model, local| model * local);
    let end = head.w_axis.truncate();
    let target = acacia_animation_core::engine::parameter_layout_vec3_defaults(&graph.parameter_layout)[0];
    assert!((end - target).length() < 0.001, "end {end}, target {target}");
}

#[test]
fn chain_node_soft_reach_changes_extension_without_stretching_bones() {
    let origin = Vec3::new(2.0, 0.0, 1.0);
    let skeleton = Skeleton3D::new(
        vec!["base".into(), "hinge".into(), "tool".into()],
        vec![-1, 0, 1],
        vec![
            BoneTransform {
                translation: origin,
                rotation: Quat::from_rotation_z(0.3),
                ..BoneTransform::IDENTITY
            },
            BoneTransform {
                translation: Vec3::Y,
                rotation: Quat::from_rotation_z(-0.6),
                ..BoneTransform::IDENTITY
            },
            BoneTransform {
                translation: Vec3::Y,
                ..BoneTransform::IDENTITY
            },
        ],
        vec![Mat4::IDENTITY; 3],
    );
    let direction = Vec3::new(0.6, 0.8, 0.0);
    for solver in [ChainIKSolver::Ccd, ChainIKSolver::Fabrik] {
        for fraction in [0.0, 0.25] {
            let mut graph = constraint_graph(
                GraphNode::IKChain {
                    input: 0,
                    out: 1,
                    config: ChainIKConfig {
                        bone_chain: vec![0, 1, 2],
                        target_param: 0,
                        pole_param: None,
                        blend_weight: 0,
                        max_iterations: 100,
                        convergence_threshold: 0.0001,
                        soft_reach: fraction,
                        solver,
                    },
                },
                0,
            );
            acacia_animation_core::engine::parameter_layout_vec3_defaults_mut(&mut graph.parameter_layout)[0] =
                origin + direction * 2.05;
            let (_, pose) = run_constraint(&skeleton, &graph, 0);
            let mut model = Mat4::IDENTITY;
            for (bone, local) in pose.local_transforms.iter().enumerate() {
                assert_eq!(local.translation, skeleton.rest_pose[bone].translation);
                assert_eq!(local.scale, skeleton.rest_pose[bone].scale);
                model *= local.to_mat4();
            }
            let distance = if fraction == 0.0 {
                2.0
            } else {
                2.0 - 0.5 * (-1.1_f32).exp()
            };
            let expected = origin + direction * distance;
            let actual = model.w_axis.truncate();
            assert!(
                actual.abs_diff_eq(expected, 0.01),
                "{solver:?} soft={fraction}: {actual}, expected {expected}"
            );
        }
    }
}

#[test]
fn layer_masks_address_original_bones_not_compact_slots() {
    let skeleton = Arc::new(skeleton());
    let id = AssetId::new();
    let mut server = server(&skeleton, id);
    let a = crate::test_assets::load(&mut server, AssetId::new(), &clip(id, 0.0));
    let b = crate::test_assets::load(&mut server, AssetId::new(), &clip(id, 10.0));
    let mut graph = graph(id, a.id());
    acacia_animation_core::engine::parameter_layout_float_names_mut(&mut graph.parameter_layout)
        .insert("alpha".into(), 0);
    *acacia_animation_core::engine::parameter_layout_float_defaults_mut(&mut graph.parameter_layout) = vec![0.8];
    graph.state_size = 8;
    graph.nodes = vec![
        GraphNode::SampleClip {
            clip: a.id().into(),
            cursor_offset: 0,
            speed_param: None,
            out: 0,
        },
        GraphNode::SampleClip {
            clip: b.id().into(),
            cursor_offset: 4,
            speed_param: None,
            out: 1,
        },
        GraphNode::LayerBlend {
            base: 0,
            overlay: 1,
            alpha_param: 0,
            out: 2,
            mask: Some(acacia_animation_core::engine::bone_mask_from_weights(vec![
                0.0, 0.25, 0.5, 0.75, 1.0,
            ])),
        },
        GraphNode::Output { input: 2 },
    ];
    let mut animator = Animator3D::new(AssetId::new(), graph.state_size, &graph.parameter_layout);
    animator.lod_level = 1;
    let mut scratch = AnimationEntityEvaluationScratch::default();
    let (pose, _) = evaluate(&skeleton, &graph, &mut animator, &mut scratch, Some(&server));
    assert_eq!(scratch.arena.slot(2).bone_count(), 3);
    assert!((pose.local_transforms[3].translation.x - 9.125).abs() < 1e-5);
    assert_eq!(pose.local_transforms[2], skeleton.rest_pose[2]);
}

use super::*;
use crate::graph::node::{ChainIKConfig, ChainIKSolver, LookAtConfig, TwoBoneIKConfig};

fn constraint_graph(node: GraphNode, state_size: u32) -> AnimationGraph {
    AnimationGraph {
        skeleton_id: AssetId::NIL,
        nodes: vec![
            GraphNode::RestPose { out: 0 },
            node,
            GraphNode::Output { input: 1 },
        ],
        parameter_layout: ParameterLayout {
            float_names: HashMap::from([("weight".into(), 0)]),
            float_defaults: vec![1.0],
            vec3_names: HashMap::from([("target".into(), 0), ("pole".into(), 1)]),
            vec3_defaults: vec![Vec3::new(2.0, 2.5, 2.0), Vec3::Z],
            ..Default::default()
        },
        clip_references: Vec::new(),
        max_concurrent_poses: 2,
        state_size,
        state_metadata: Vec::new(),
    }
}

fn run_constraint(
    skeleton: &Skeleton,
    graph: &AnimationGraph,
    lod: u8,
) -> (Animator3D, PoseOutput) {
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
fn retained_look_at_keeps_original_state_slot_when_preceding_bone_is_culled() {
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
                clamp_horizontal: 60.0,
                clamp_vertical: 45.0,
                speed: 10.0,
            },
        },
        32,
    );
    let (full, full_pose) = run_constraint(&skeleton, &graph, 0);
    let (compact, compact_pose) = run_constraint(&skeleton, &graph, 1);
    assert_eq!(compact.graph_instance.state[..16], [0; 16]);
    assert_eq!(
        compact.graph_instance.state[16..],
        full.graph_instance.state[16..]
    );
    assert!(
        compact_pose.local_transforms[3]
            .rotation
            .abs_diff_eq(full_pose.local_transforms[3].rotation, 1e-6)
    );
    assert_ne!(
        compact_pose.local_transforms[3].rotation,
        skeleton.rest_pose[3].rotation
    );
    assert_eq!(compact_pose.local_transforms[4], skeleton.rest_pose[4]);
}

#[test]
fn complete_ik_chains_remap_and_omitted_chains_bypass_solver() {
    let skeleton = skeleton();
    for solver in [None, Some(ChainIKSolver::CCD), Some(ChainIKSolver::FABRIK)] {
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
        let (_, compact) = run_constraint(&skeleton, &graph, 1);
        for bone in [0, 1, 3] {
            assert!(
                compact.local_transforms[bone]
                    .rotation
                    .abs_diff_eq(full.local_transforms[bone].rotation, 1e-6)
            );
        }
        let (_, omitted) = run_constraint(&skeleton, &graph, 2);
        assert_eq!(omitted.local_transforms, skeleton.rest_pose);
    }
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
                solver: ChainIKSolver::FABRIK,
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
    let target = graph.parameter_layout.vec3_defaults[0];
    assert!(
        (end - target).length() < 0.001,
        "end {end}, target {target}"
    );
}

#[test]
fn layer_masks_address_original_bones_not_compact_slots() {
    let skeleton = Arc::new(skeleton());
    let id = AssetId::new();
    let mut server = server(&skeleton, id);
    let a = crate::test_assets::load(&mut server, AssetId::new(), &clip(id, 0.0));
    let b = crate::test_assets::load(&mut server, AssetId::new(), &clip(id, 10.0));
    let mut graph = graph(id, a.id());
    graph.parameter_layout.float_names.insert("alpha".into(), 0);
    graph.parameter_layout.float_defaults = vec![0.8];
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
            mask: Some(crate::pose::BoneMask {
                weights: vec![0.0, 0.25, 0.5, 0.75, 1.0],
            }),
        },
        GraphNode::Output { input: 2 },
    ];
    let mut animator = Animator3D::new(AssetId::new(), graph.state_size, &graph.parameter_layout);
    animator.lod_level = 1;
    let mut scratch = AnimationEntityEvaluationScratch::default();
    let (pose, _) = evaluate(
        &skeleton,
        &graph,
        &mut animator,
        &mut scratch,
        Some(&server),
    );
    assert_eq!(scratch.arena.slot(2).bone_count(), 3);
    assert!((pose.local_transforms[3].translation.x - 9.125).abs() < 1e-5);
    assert_eq!(pose.local_transforms[2], skeleton.rest_pose[2]);
}

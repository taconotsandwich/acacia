#[test]
fn settled_static_graph_waits_for_parameter_revision() {
    let skeleton = Arc::new(make_test_skeleton(1));
    let mut layout = ParameterLayout::default();
    acacia_animation_core::engine::parameter_layout_vec3_names_mut(&mut layout).insert("target".to_string(), 0);
    let graph = AnimationGraph3D {
        skeleton_id: AssetId::NIL,
        nodes: vec![
            GraphNode::RestPose { out: 0 },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: layout.clone(),
        clip_references: Vec::new(),
        max_concurrent_poses: 1,
        state_size: 0,
        state_metadata: Vec::new(),
    };
    let mut animator = Animator3D::new(AssetId::NIL, 0, &layout);
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let mut scratch = AnimationEntityEvaluationScratch::default();
    let entity = Entity::new(0, 1);

    assert!(scratch.needs_evaluation(&skeleton, &graph, &animator));
    evaluate_single_entity_with_runtime(
        &skeleton,
        &graph,
        &mut animator,
        AnimationEvalTargets {
            pose_output: &mut pose_output,
            skinning: &mut skinning,
            root_motion: None,
            morph_weights: None,
        },
        AnimationEvalOptions {
            dt: 1.0 / 60.0,
            asset_server: None,
        },
        entity,
        AnimationRuntimeInputs {
            skeleton_id: graph.skeleton_id,
            physics_world: None,
            entity_global: None,
            tag_events: None,
            engine_events: None,
            motion_match_lod_level: 0,
            motion_match_lod_config: None,
            motion_match_async_queries: None,
            scratch: &mut scratch,
            prefetch: None,
            debug: None,
        },
    );

    assert!(!scratch.needs_evaluation(&skeleton, &graph, &animator));
    assert!(animator
        .parameters
        .set_vec3(&layout, "target", Vec3::X));
    assert!(scratch.needs_evaluation(&skeleton, &graph, &animator));
}

#[test]
fn sampled_graph_remains_continuously_evaluated() {
    let skeleton = make_test_skeleton(1);
    let graph = make_simple_graph();
    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
    let mut scratch = AnimationEntityEvaluationScratch::default();

    scratch
        .prepare_lod(&skeleton, &graph, &mut animator)
        .unwrap();
    scratch.finish_evaluation(&skeleton, &graph, &animator, false);

    assert!(scratch.needs_evaluation(&skeleton, &graph, &animator));
}

#[test]
fn controller_restore_invalidates_a_settled_pose_even_with_unchanged_parameters() {
    let skeleton = make_test_skeleton(1);
    let mut graph = make_simple_graph();
    graph.nodes = vec![
        GraphNode::RestPose { out: 0 },
        GraphNode::Output { input: 0 },
    ];
    graph.state_size = 0;
    graph.clip_references.clear();
    let handle = acacia_loader::Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(&handle, graph));
    let graph = handle.get().unwrap();
    let mut animator = Animator3D::from_graph_handle(handle);
    let saved = animator.capture_state().unwrap();
    let mut scratch = AnimationEntityEvaluationScratch::default();
    scratch.finish_evaluation(&skeleton, &graph, &animator, false);
    assert!(!scratch.needs_evaluation(&skeleton, &graph, &animator));
    animator.restore_state(&saved).unwrap();
    assert!(scratch.needs_evaluation(&skeleton, &graph, &animator));
}

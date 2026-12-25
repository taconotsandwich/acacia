#[test]
fn test_animation_evaluate_rebinds_graph_to_new_clip_without_carrying_state() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin3D);

    let graph_a_id = AssetId::new();
    let graph_b_id = AssetId::new();
    let clip_a_id = AssetId::new();
    let clip_b_id = AssetId::new();
    let clip_a = make_translation_clip(AssetId::NIL, 4.0);
    let clip_b = make_translation_clip(AssetId::NIL, 10.0);
    {
        let server = app.world.resource_mut::<AssetServer>();
        let clip_a_handle = server.load_from_bytes::<AnimationClip3D>(
            clip_a_id,
            &crate::asset_codec::encode(&clip_a).unwrap(),
        );
        assert_eq!(clip_a_handle.state(), AssetState::Loaded);
        let clip_b_handle = server.load_from_bytes::<AnimationClip3D>(
            clip_b_id,
            &crate::asset_codec::encode(&clip_b).unwrap(),
        );
        assert_eq!(clip_b_handle.state(), AssetState::Loaded);
    }

    let graph_a = AnimationGraph3D {
        skeleton_id: AssetId::NIL,
        nodes: vec![
            GraphNode::SampleClip {
                clip: (clip_a_id).into(),
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![clip_a_id],
        max_concurrent_poses: 1,
        state_size: 4,
        state_metadata: Vec::new(),
    };
    let graph_b = AnimationGraph3D {
        skeleton_id: AssetId::NIL,
        nodes: vec![
            GraphNode::SampleClip {
                clip: (clip_b_id).into(),
                cursor_offset: 4,
                speed_param: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![clip_b_id],
        max_concurrent_poses: 1,
        state_size: 8,
        state_metadata: Vec::new(),
    };
    let graph_a_handle = loaded_handle(graph_a_id, graph_a);
    let graph_b_handle = loaded_handle(graph_b_id, graph_b);

    let entity = app.world.spawn();
    app.world.insert(
        entity,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), make_test_skeleton(2)),
        },
    );
    app.world
        .insert(entity, Animator3D::from_graph_handle(graph_a_handle));
    app.world.insert(entity, PoseOutput::new(2));
    app.world.insert(
        entity,
        SkinningData {
            matrices: Vec::new(),
        },
    );

    acacia_app::engine::TimeState::of_mut(&mut app.world
        .resource_mut::<Time>())
        .advance_seconds_before_schedule(0.25);
    app.run_once();

    {
        let pose_output = app.world.get::<PoseOutput>(entity).unwrap();
        assert!((pose_output.local_transforms[0].translation.x - 1.0).abs() < 1e-5);
        let animator = app.world.get::<Animator3D>(entity).unwrap();
        assert_eq!(animator.graph_instance.state.len(), 4);
        assert_eq!(
            f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()),
            0.25
        );
    }

    {
        let mut animator = app.world.get_mut::<Animator3D>(entity).unwrap();
        animator.set_graph_handle(graph_b_handle);
        animator.reset_graph_state();
    }

    acacia_app::engine::TimeState::of_mut(&mut app.world
        .resource_mut::<Time>())
        .advance_seconds_before_schedule(0.25);
    app.update();

    let pose_output = app.world.get::<PoseOutput>(entity).unwrap();
    let translation_x = pose_output.local_transforms[0].translation.x;
    assert!(
        (translation_x - 2.5).abs() < 1e-5,
        "graph B must sample a fresh cursor at 0.25 for x=2.5; carried state would sample 0.5 for x=5.0, got {translation_x}"
    );
    let animator = app.world.get::<Animator3D>(entity).unwrap();
    assert_eq!(animator.graph_instance.state.len(), 8);
    assert_eq!(
        f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()),
        0.25
    );
    assert_eq!(
        f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()),
        0.0
    );
}

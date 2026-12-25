#[test]
fn test_evaluate_single_entity_blend_space_2d_sync_samples_and_advances_cursors() {
    let skeleton = make_test_skeleton(1);
    let left_id = AssetId::new();
    let right_id = AssetId::new();
    let left = make_translation_clip(AssetId::NIL, 0.0);
    let right = make_translation_clip(AssetId::NIL, 10.0);
    let server = server_with_clips(&[(left_id, left), (right_id, right)]);

    let mut layout = ParameterLayout::default();
    acacia_animation_core::engine::parameter_layout_float_names_mut(&mut layout).insert("x".into(), 0);
    acacia_animation_core::engine::parameter_layout_float_names_mut(&mut layout).insert("y".into(), 1);
    let graph = AnimationGraph3D {
        skeleton_id: AssetId::NIL,
        nodes: vec![
            GraphNode::BlendSpace2D {
                entries: vec![
                    crate::graph::node::BlendEntry2D {
                        position: [0.0, 0.0],
                        clip: (left_id).into(),
                        cursor_offset: 0,
                    },
                    crate::graph::node::BlendEntry2D {
                        position: [1.0, 0.0],
                        clip: (right_id).into(),
                        cursor_offset: 4,
                    },
                ],
                param_x: 0,
                param_y: 1,
                sync: Some(SyncGroupConfig {
                    group_name: "locomotion".into(),
                    marker_based: true,
                }),
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: layout.clone(),
        clip_references: vec![left_id, right_id],
        max_concurrent_poses: 1,
        state_size: 8,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
    assert!(animator.set_float(&acacia_animation_core::engine::animation_float_named("x"), 0.5));
    assert!(animator.set_float(&acacia_animation_core::engine::animation_float_named("y"), 0.0));
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    assert!(
        (pose_output.local_transforms[0].translation.x - 2.5).abs() < 1e-5,
        "expected synced blend pose to sample both clips"
    );
    assert!(
        (f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()) - 0.5).abs()
            < 1e-6
    );
    assert!(
        (f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5).abs()
            < 1e-6
    );
}

#[test]
fn test_evaluate_single_entity_autoloads_catalog_clip() {
    let skeleton = make_test_skeleton(2);
    let clip_id = AssetId::new();
    let clip = make_translation_clip(AssetId::NIL, 8.0);
    let graph = AnimationGraph3D {
        skeleton_id: AssetId::NIL,
        nodes: vec![
            GraphNode::SampleClip {
                clip: clip_id.into(),
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![clip_id],
        max_concurrent_poses: 1,
        state_size: 4,
        state_metadata: Vec::new(),
    };
    let catalog = TomlCatalog::from_toml(&format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "animations.bin"
compression = "none"

[[entries]]
asset_id = "{clip_id}"
type_name = "acacia.animation3d.animationclip3d"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/clips/walk.acaciadata"]
"#
    ))
    .unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(clip_id, crate::asset_codec::encode(&clip).expect("serialize clip"));
    let mut server = AssetServer::new();
    server.register_loader(AnimationClip3DLoader);
    server.add_catalog(catalog);

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
    let mut pose_output = PoseOutput::new(2);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let entity = Entity::new(0, 1);

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        entity,
    );
    assert_eq!(pose_output.local_transforms, skeleton.rest_pose);

    let handle = server
        .get_handle::<AnimationClip3D>(clip_id)
        .expect("catalog clip should create an AssetServer handle");
    assert_ne!(
        handle.state(),
        AssetState::Loaded,
        "clip must not resolve before its bytes are reachable"
    );

    // Whether a catalog load finishes inside `AssetServer::load` is decided by
    // `acacia-loader/async-loading`, so withholding the provider until here is
    // what makes the rest-pose fallback above observable under either build.
    server.add_provider(provider);
    let handle = server.retry::<AnimationClip3D>(clip_id);
    let start = std::time::Instant::now();
    while handle.state() != AssetState::Loaded {
        if handle.state() == AssetState::Failed {
            panic!("catalog clip load failed: {:?}", acacia_loader::engine::handle_error(&handle).as_deref());
        }
        assert!(
            start.elapsed() <= std::time::Duration::from_secs(5),
            "catalog clip load timed out"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        entity,
    );

    assert!((pose_output.local_transforms[0].translation.x - 4.0).abs() < 1e-5);
    assert_eq!(pose_output.local_transforms[1], skeleton.rest_pose[1]);
}

#[test]
fn test_evaluate_single_entity_skinning_matrices() {
    let skeleton = make_test_skeleton(2);
    let graph = make_simple_graph();
    let layout = &graph.parameter_layout;

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, layout);
    let mut pose_output = PoseOutput::new(2);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let entity = Entity::new(1, 1);

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 1.0 / 60.0,
            asset_server: None,
        },
        entity,
    );

    // With identity inverse bind matrices, skinning matrices should equal
    // the model-space transforms computed from the local pose chain.
    assert_eq!(skinning.matrices.len(), 2);

    // Root bone: model-space == local-space.
    let root_expected = pose_output.local_transforms[0].to_mat4();
    let root_diff = (skinning.matrices[0] - root_expected).abs_diff_eq(Mat4::ZERO, 1e-5);
    assert!(root_diff, "root skinning matrix mismatch");

    // Child bone: model-space == parent * local.
    let child_expected =
        pose_output.local_transforms[0].to_mat4() * pose_output.local_transforms[1].to_mat4();
    let child_diff = (skinning.matrices[1] - child_expected).abs_diff_eq(Mat4::ZERO, 1e-5);
    assert!(child_diff, "child skinning matrix mismatch");
}

#[test]
fn test_evaluate_single_entity_resets_triggers() {
    let skeleton = make_test_skeleton(1);
    let graph = make_simple_graph();

    let mut layout = ParameterLayout::default();
    acacia_animation_core::engine::parameter_layout_trigger_names_mut(&mut layout).insert("jump".into(), 0);

    let graph_with_trigger = AnimationGraph3D {
        skeleton_id: AssetId::NIL,
        parameter_layout: layout.clone(),
        ..graph
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph_with_trigger.state_size, &layout);
    animator.trigger(&acacia_animation_core::engine::animation_trigger_named("jump"));
    assert!(animator.parameters.trigger(0));

    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let entity = Entity::new(0, 1);

    evaluate_single_entity(
        &skeleton,
        &graph_with_trigger,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 1.0 / 60.0,
            asset_server: None,
        },
        entity,
    );

    // Triggers should be reset after evaluation.
    assert!(
        !animator.parameters.trigger(0),
        "trigger should be reset after evaluation"
    );
}

#[test]
fn test_evaluate_single_entity_disabled_speed() {
    let skeleton = make_test_skeleton(1);
    let clip_id = AssetId::new();
    let server = server_with_clips(&[(clip_id, make_translation_clip(AssetId::NIL, 1.0))]);
    let mut graph = make_simple_graph();
    let GraphNode::SampleClip { clip, .. } = &mut graph.nodes[0] else {
        unreachable!()
    };
    *clip = clip_id.into();
    graph.clip_references = vec![clip_id];
    let layout = &graph.parameter_layout;

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, layout);
    animator.speed = 2.0;

    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let entity = Entity::new(0, 1);

    // First evaluation at speed 2.0.
    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 1.0 / 60.0,
            asset_server: Some(&server),
        },
        entity,
    );

    // The cursor should have advanced by dt * speed (2.0 * 1/60).
    // The cursor is stored as an f32 at offset 0 in the graph instance state.
    let cursor_bytes: [u8; 4] = animator.graph_instance.state[0..4].try_into().unwrap();
    let cursor = f32::from_le_bytes(cursor_bytes);
    let expected = (1.0 / 60.0) * 2.0;
    assert!(
        (cursor - expected).abs() < 1e-6,
        "cursor should advance by dt*speed, got {cursor}, expected {expected}"
    );
}

#[test]
fn test_evaluate_single_entity_no_output_node() {
    let skeleton = make_test_skeleton(2);

    // Graph with no Output node.
    let graph = AnimationGraph3D {
        skeleton_id: AssetId::NIL,
        nodes: vec![GraphNode::SampleClip {
            clip: (AssetId::NIL).into(),
            cursor_offset: 0,
            speed_param: None,
            out: 0,
        }],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![],
        max_concurrent_poses: 4,
        state_size: 4,
        state_metadata: Vec::new(),
    };
    let layout = &graph.parameter_layout;

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, layout);
    let mut pose_output = PoseOutput::new(2);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let entity = Entity::new(0, 1);

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 1.0 / 60.0,
            asset_server: None,
        },
        entity,
    );

    // With no output node, should fall back to rest pose.
    for (i, bt) in pose_output.local_transforms.iter().enumerate() {
        assert_eq!(
            *bt, skeleton.rest_pose[i],
            "bone {i} should fall back to rest pose when no Output node"
        );
    }
    assert_eq!(skinning.matrices.len(), 2);
}

#[test]
fn test_animation_evaluate_resolves_loaded_graph_from_asset_server() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin3D);

    let graph_id = AssetId::new();
    let graph = make_simple_graph();
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        server.register_loader(TestGraphLoader {
            graph: graph.clone(),
        });
        add_test_graph_catalog(&mut server, graph_id);
        let handle = server.load_from_bytes::<AnimationGraph3D>(graph_id, b"graph");
        assert_eq!(handle.state(), AssetState::Loaded);
    }

    let skeleton = make_test_skeleton(3);
    let skeleton_id = AssetId::new();
    let skeleton_handle = loaded_handle(skeleton_id, skeleton.clone());
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        SkeletonRef {
            skeleton: skeleton_handle,
        },
    );
    app.world.insert(
        entity,
        Animator3D::new(graph_id, 0, &ParameterLayout::default()),
    );
    app.world.insert(entity, PoseOutput::new(3));
    app.world.insert(
        entity,
        SkinningData {
            matrices: Vec::new(),
        },
    );

    app.run_once();

    let animator = app.world.get::<Animator3D>(entity).unwrap();
    assert_eq!(animator.graph_instance.graph_id(), graph_id);
    assert_eq!(
        animator.graph_instance.state.len(),
        graph.state_size as usize
    );
    assert_eq!(animator.parameter_layout, graph.parameter_layout);

    let pose_output = app.world.get::<PoseOutput>(entity).unwrap();
    assert_eq!(pose_output.local_transforms, skeleton.rest_pose);

    let skinning = app.world.get::<SkinningData>(entity).unwrap();
    assert_eq!(skinning.matrices.len(), 3);
}

#[test]
fn animation_evaluate_adopts_asset_server_skeleton_handle() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin3D);

    let skeleton = make_test_skeleton(2);
    let skeleton_id = AssetId::new();
    let bytes = crate::asset_codec::encode(&skeleton).unwrap();
    let loaded = app
        .world
        .resource_mut::<AssetServer>()
        .load_from_bytes::<Skeleton3D>(skeleton_id, &bytes);
    assert_eq!(loaded.state(), AssetState::Loaded);

    let entity = app.world.spawn();
    app.world.insert(
        entity,
        SkeletonRef {
            skeleton: Handle::new(skeleton_id),
        },
    );
    app.world.insert(
        entity,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    app.world.insert(entity, PoseOutput::new(2));
    app.world.insert(
        entity,
        SkinningData {
            matrices: Vec::new(),
        },
    );

    app.run_once();

    assert!(app
        .world
        .get::<SkeletonRef>(entity)
        .unwrap()
        .skeleton
        .get()
        .is_some());
    assert_eq!(
        app.world
            .get::<PoseOutput>(entity)
            .unwrap()
            .local_transforms,
        skeleton.rest_pose
    );
}

#[test]
fn animation_evaluate_clears_controller_outputs_when_skeleton_is_missing() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin3D);

    let missing_skeleton = Handle::<Skeleton3D>::new(AssetId::new());
    acacia_loader::engine::handle_set_missing(&missing_skeleton);
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        SkeletonRef {
            skeleton: missing_skeleton,
        },
    );
    app.world.insert(
        entity,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    app.world.insert(entity, PoseOutput::new(1));
    app.world.insert(
        entity,
        SkinningData {
            matrices: vec![Mat4::from_translation(Vec3::X)],
        },
    );
    app.world.insert(
        entity,
        MorphWeights {
            weights: vec![("Stale".to_string(), 1.0)],
        },
    );

    app.run_once();

    assert!(app
        .world
        .get::<SkinningData>(entity)
        .unwrap()
        .matrices
        .is_empty());
    assert!(app
        .world
        .get::<MorphWeights>(entity)
        .unwrap()
        .weights
        .is_empty());
}

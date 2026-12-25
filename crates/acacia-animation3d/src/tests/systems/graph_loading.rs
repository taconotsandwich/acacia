#[derive(Clone)]
struct ReloadingGraphLoader {
    graph: std::sync::Arc<std::sync::RwLock<AnimationGraph3D>>,
}

impl AssetLoader for ReloadingGraphLoader {
    type Asset = AnimationGraph3D;

    fn load(
        &self,
        _bytes: &[u8],
        _ctx: &mut LoadContext,
    ) -> Result<AnimationGraph3D, AssetError> {
        Ok(self
            .graph
            .read()
            .expect("reloading graph lock poisoned")
            .clone())
    }

    fn extensions(&self) -> &[&str] {
        &["acag-test"]
    }
}

#[test]
fn test_animation_evaluate_samples_loaded_clip_asset() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin3D);

    let graph_id = AssetId::new();
    let clip_id = AssetId::new();
    let clip = make_translation_clip(AssetId::NIL, 4.0);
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
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        server.register_loader(TestGraphLoader {
            graph: graph.clone(),
        });
        add_test_graph_catalog(&mut server, graph_id);
        let graph_handle = server.load_from_bytes::<AnimationGraph3D>(graph_id, b"graph");
        assert_eq!(graph_handle.state(), AssetState::Loaded);
        let clip_bytes = crate::asset_codec::encode(&clip).expect("serialize clip");
        let clip_handle = server.load_from_bytes::<AnimationClip3D>(clip_id, &clip_bytes);
        assert_eq!(clip_handle.state(), AssetState::Loaded);
    }

    let skeleton = make_test_skeleton(2);
    let skeleton_handle = loaded_handle(AssetId::new(), skeleton.clone());
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        SkeletonRef {
            skeleton: skeleton_handle,
        },
    );
    app.world.insert(
        entity,
        Animator3D::new(graph_id, graph.state_size, &graph.parameter_layout),
    );
    app.world.insert(entity, PoseOutput::new(2));
    app.world.insert(
        entity,
        SkinningData {
            matrices: Vec::new(),
        },
    );

    app.run_once();

    let pose_output = app.world.get::<PoseOutput>(entity).unwrap();
    assert!(pose_output.local_transforms[0].translation.x > 0.0);
    assert_eq!(pose_output.local_transforms[1], skeleton.rest_pose[1]);
}

#[test]
fn test_animation_evaluate_carries_sample_clip_cursor_across_graph_reload() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin3D);

    let graph_id = AssetId::new();
    let clip_id = AssetId::new();
    let make_graph = |cursor_offset| AnimationGraph3D {
        skeleton_id: AssetId::NIL,
        nodes: vec![
            GraphNode::SampleClip {
                clip: clip_id.into(),
                cursor_offset,
                speed_param: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![clip_id],
        max_concurrent_poses: 1,
        state_size: cursor_offset + 4,
        state_metadata: vec![
            crate::graph::node::StateDebugInfo {
                source_node: None,
                node_name: "SampleClip_1".to_string(),
                editor_position: [0.0, 0.0],
                node_type: "SampleClip".to_string(),
                source_id: 0,
            },
            crate::graph::node::StateDebugInfo {
                source_node: None,
                node_name: "Output".to_string(),
                editor_position: [0.0, 0.0],
                node_type: "Output".to_string(),
                source_id: 0,
            },
        ],
    };
    let initial_graph = make_graph(0);
    let reloaded_graph = make_graph(4);
    let loader_graph = std::sync::Arc::new(std::sync::RwLock::new(initial_graph.clone()));
    let clip = make_translation_clip(AssetId::NIL, 4.0);
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        server.register_loader(ReloadingGraphLoader {
            graph: std::sync::Arc::clone(&loader_graph),
        });
        add_test_graph_catalog(&mut server, graph_id);
        let graph_handle = server.load_from_bytes::<AnimationGraph3D>(graph_id, b"graph");
        assert_eq!(graph_handle.state(), AssetState::Loaded);
        let clip_bytes = crate::asset_codec::encode(&clip).expect("serialize clip");
        let clip_handle = server.load_from_bytes::<AnimationClip3D>(clip_id, &clip_bytes);
        assert_eq!(clip_handle.state(), AssetState::Loaded);
    }

    let skeleton = make_test_skeleton(2);
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), skeleton),
        },
    );
    app.world.insert(
        entity,
        Animator3D::new(
            graph_id,
            initial_graph.state_size,
            &initial_graph.parameter_layout,
        ),
    );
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

    let cursor_before_reload = {
        let animator = app.world.get::<Animator3D>(entity).unwrap();
        f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap())
    };
    assert!(cursor_before_reload > 0.0);

    *loader_graph.write().expect("reloading graph lock poisoned") = reloaded_graph;
    app.world
        .resource::<AssetServer>()
        .perform_reload(graph_id, b"reloaded graph")
        .expect("graph reload should succeed");
    acacia_app::engine::TimeState::of_mut(&mut app.world
        .resource_mut::<Time>())
        .advance_seconds_before_schedule(0.25);
    app.update();

    let animator = app.world.get::<Animator3D>(entity).unwrap();
    let cursor_after_reload =
        f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap());
    assert!(
        cursor_after_reload > cursor_before_reload,
        "reloaded clip cursor should continue past {cursor_before_reload}, got {cursor_after_reload}"
    );
}

#[test]
fn test_animation_evaluate_rejects_graph_authored_for_different_skeleton() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin3D);

    let graph_id = AssetId::new();
    let clip_id = AssetId::new();
    let authored_skeleton_id = AssetId::new();
    let entity_skeleton_id = AssetId::new();
    let clip = make_translation_clip(AssetId::NIL, 4.0);
    let graph = AnimationGraph3D {
        skeleton_id: authored_skeleton_id,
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
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        server.register_loader(TestGraphLoader {
            graph: graph.clone(),
        });
        add_test_graph_catalog(&mut server, graph_id);
        let graph_handle = server.load_from_bytes::<AnimationGraph3D>(graph_id, b"graph");
        assert_eq!(graph_handle.state(), AssetState::Loaded);
        let clip_bytes = crate::asset_codec::encode(&clip).expect("serialize clip");
        let clip_handle = server.load_from_bytes::<AnimationClip3D>(clip_id, &clip_bytes);
        assert_eq!(clip_handle.state(), AssetState::Loaded);
    }

    let skeleton = make_test_skeleton(2);
    let skeleton_handle = loaded_handle(entity_skeleton_id, skeleton.clone());
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        SkeletonRef {
            skeleton: skeleton_handle,
        },
    );
    app.world.insert(
        entity,
        Animator3D::new(graph_id, graph.state_size, &graph.parameter_layout),
    );
    app.world.insert(entity, PoseOutput::new(2));
    app.world.insert(
        entity,
        SkinningData {
            matrices: Vec::new(),
        },
    );

    app.run_once();

    let pose_output = app.world.get::<PoseOutput>(entity).unwrap();
    assert_eq!(pose_output.local_transforms, skeleton.rest_pose);
}

#[test]
fn test_animation_evaluate_autoloads_catalog_graph() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin3D);

    let graph_id = AssetId::new();
    let graph = make_simple_graph();
    let catalog = TomlCatalog::from_toml(&format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "animations.bin"
compression = "none"

[[entries]]
asset_id = "{graph_id}"
type_name = "acacia.animation3d.animationgraph"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/graphs/simple.acag-test"]
"#
    ))
    .unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(graph_id, b"graph".to_vec());
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        server.register_loader(TestGraphLoader {
            graph: graph.clone(),
        });
        server.add_catalog(catalog);
        server.add_provider(provider);
    }

    let skeleton = make_test_skeleton(2);
    let skeleton_handle = loaded_handle(AssetId::new(), skeleton.clone());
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
    app.world.insert(entity, PoseOutput::new(2));
    app.world.insert(
        entity,
        SkinningData {
            matrices: Vec::new(),
        },
    );

    app.run_once();

    let handle = {
        let server = app.world.resource::<AssetServer>();
        server
            .get_handle::<AnimationGraph3D>(graph_id)
            .expect("catalog graph should create an AssetServer handle")
    };
    let start = std::time::Instant::now();
    while handle.state() != AssetState::Loaded {
        if handle.state() == AssetState::Failed {
            panic!("catalog graph load failed: {:?}", acacia_loader::engine::handle_error(&handle).as_deref());
        }
        assert!(
            start.elapsed() <= std::time::Duration::from_secs(5),
            "catalog graph load timed out"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    app.update();

    let animator = app.world.get::<Animator3D>(entity).unwrap();
    assert_eq!(animator.graph_instance.graph_id(), graph_id);
    assert_eq!(
        animator.graph_instance.state.len(),
        graph.state_size as usize
    );

    let pose_output = app.world.get::<PoseOutput>(entity).unwrap();
    assert_eq!(pose_output.local_transforms, skeleton.rest_pose);
}

#[test]
fn test_animation_evaluate_uses_loaded_graph_handle_without_server_lookup() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin3D);

    let graph_id = AssetId::new();
    let graph = make_simple_graph();
    let graph_handle = loaded_handle(graph_id, graph.clone());
    let skeleton = make_test_skeleton(2);
    let skeleton_handle = loaded_handle(AssetId::new(), skeleton.clone());
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        SkeletonRef {
            skeleton: skeleton_handle,
        },
    );
    app.world
        .insert(entity, Animator3D::from_graph_handle(graph_handle));
    app.world.insert(entity, PoseOutput::new(2));
    app.world.insert(
        entity,
        SkinningData {
            matrices: Vec::new(),
        },
    );

    app.run_once();

    let animator = app.world.get::<Animator3D>(entity).unwrap();
    assert_eq!(
        animator.graph_instance.state.len(),
        graph.state_size as usize
    );

    let pose_output = app.world.get::<PoseOutput>(entity).unwrap();
    assert_eq!(pose_output.local_transforms, skeleton.rest_pose);
}

#[test]
fn test_animation_evaluate_missing_graph_falls_back_without_failed_handle() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin3D);

    let graph_id = AssetId::new();
    let skeleton = make_test_skeleton(2);
    let skeleton_handle = loaded_handle(AssetId::new(), skeleton.clone());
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
    app.world.insert(entity, PoseOutput::new(2));
    app.world.insert(
        entity,
        SkinningData {
            matrices: Vec::new(),
        },
    );

    app.run_once();

    let pose_output = app.world.get::<PoseOutput>(entity).unwrap();
    assert_eq!(pose_output.local_transforms, skeleton.rest_pose);

    let server = app.world.resource::<AssetServer>();
    assert!(server
        .get_handle::<AnimationGraph3D>(graph_id)
        .is_none());
}

#[test]
fn missing_non_nil_graph_clears_stale_morph_weights_but_nil_graph_preserves_manual_weights() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin3D);

    let skeleton = make_test_skeleton(1);
    let missing_graph_id = AssetId::new();
    let missing_graph = Handle::<AnimationGraph3D>::new(missing_graph_id);
    acacia_loader::engine::handle_set_missing(&missing_graph);
    let missing_entity = app.world.spawn();
    app.world.insert(
        missing_entity,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), skeleton.clone()),
        },
    );
    let mut missing_animator = Animator3D::new(missing_graph_id, 0, &ParameterLayout::default());
    missing_animator.set_graph_handle(missing_graph);
    app.world.insert(missing_entity, missing_animator);
    app.world.insert(missing_entity, PoseOutput::new(1));
    app.world.insert(
        missing_entity,
        SkinningData {
            matrices: Vec::new(),
        },
    );
    app.world.insert(
        missing_entity,
        MorphWeights {
            weights: vec![("Stale".to_string(), 1.0)],
        },
    );

    let manual_entity = app.world.spawn();
    app.world.insert(
        manual_entity,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), skeleton),
        },
    );
    app.world.insert(
        manual_entity,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    app.world.insert(manual_entity, PoseOutput::new(1));
    app.world.insert(
        manual_entity,
        SkinningData {
            matrices: Vec::new(),
        },
    );
    app.world.insert(
        manual_entity,
        MorphWeights {
            weights: vec![("Manual".to_string(), 0.5)],
        },
    );

    app.run_once();

    assert!(app
        .world
        .get::<MorphWeights>(missing_entity)
        .unwrap()
        .weights
        .is_empty());
    assert_eq!(
        app.world
            .get::<MorphWeights>(manual_entity)
            .unwrap()
            .weights,
        vec![("Manual".to_string(), 0.5)]
    );
}

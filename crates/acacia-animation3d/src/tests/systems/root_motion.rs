#[test]
fn test_evaluate_single_entity_writes_root_motion_delta() {
    let skeleton = make_test_skeleton(1);
    let clip_id = AssetId::new();
    let clip = make_root_motion_clip(AssetId::NIL, 4.0);
    let server = server_with_clips(&[(clip_id, clip)]);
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

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData { matrices: Vec::new() };
    let mut root_motion = RootMotionDelta::default();

    evaluate_single_entity_with_outputs(
        &skeleton,
        &graph,
        &mut animator,
        AnimationEvalTargets {
            pose_output: &mut pose_output,
            skinning: &mut skinning,
            root_motion: Some(&mut root_motion),
            morph_weights: None,
        },
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    assert!((root_motion.translation.x - 2.0).abs() < 1e-5);
    assert_eq!(root_motion.rotation, Quat::IDENTITY);
    assert_eq!(pose_output.local_transforms[0].translation, Vec3::ZERO);
}

#[test]
fn test_evaluate_single_entity_writes_full_loop_root_motion_delta() {
    let skeleton = make_test_skeleton(1);
    let clip_id = AssetId::new();
    let mut clip = make_root_motion_clip(AssetId::NIL, 1.0);
    clip.loop_mode = LoopMode::Loop;
    let server = server_with_clips(&[(clip_id, clip)]);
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

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData { matrices: Vec::new() };
    let mut root_motion = RootMotionDelta::default();

    evaluate_single_entity_with_outputs(
        &skeleton,
        &graph,
        &mut animator,
        AnimationEvalTargets {
            pose_output: &mut pose_output,
            skinning: &mut skinning,
            root_motion: Some(&mut root_motion),
            morph_weights: None,
        },
        AnimationEvalOptions {
            dt: 1.0,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    assert!((root_motion.translation.x - 1.0).abs() < 1e-5);
}

#[test]
fn test_evaluate_single_entity_blend_space_1d_blends_root_motion_delta() {
    let skeleton = make_test_skeleton(1);
    let slow_id = AssetId::new();
    let fast_id = AssetId::new();
    let slow = make_root_motion_clip(AssetId::NIL, 2.0);
    let fast = make_root_motion_clip(AssetId::NIL, 6.0);
    let server = server_with_clips(&[(slow_id, slow), (fast_id, fast)]);

    let mut layout = ParameterLayout::default();
    acacia_animation_core::engine::parameter_layout_float_names_mut(&mut layout).insert("speed".into(), 0);
    let graph = AnimationGraph3D {
        skeleton_id: AssetId::NIL,
        nodes: vec![
            GraphNode::BlendSpace1D {
                entries: vec![
                    crate::graph::node::BlendEntry1D {
                        position: 0.0,
                        clip: (slow_id).into(),
                        cursor_offset: 0,
                    },
                    crate::graph::node::BlendEntry1D {
                        position: 1.0,
                        clip: (fast_id).into(),
                        cursor_offset: 4,
                    },
                ],
                param: 0,
                sync: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: layout.clone(),
        clip_references: vec![slow_id, fast_id],
        max_concurrent_poses: 1,
        state_size: 8,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
    assert!(animator.set_float(&acacia_animation_core::engine::animation_float_named("speed"), 0.5));
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData { matrices: Vec::new() };
    let mut root_motion = RootMotionDelta::default();

    evaluate_single_entity_with_outputs(
        &skeleton,
        &graph,
        &mut animator,
        AnimationEvalTargets {
            pose_output: &mut pose_output,
            skinning: &mut skinning,
            root_motion: Some(&mut root_motion),
            morph_weights: None,
        },
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    assert!((root_motion.translation.x - 2.0).abs() < 1e-5);
}

#[test]
fn test_evaluate_single_entity_blend_space_2d_blends_root_motion_delta() {
    let skeleton = make_test_skeleton(1);
    let left_id = AssetId::new();
    let right_id = AssetId::new();
    let left = make_root_motion_clip(AssetId::NIL, 2.0);
    let right = make_root_motion_clip(AssetId::NIL, 6.0);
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
                sync: None,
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
    let mut skinning = SkinningData { matrices: Vec::new() };
    let mut root_motion = RootMotionDelta::default();

    evaluate_single_entity_with_outputs(
        &skeleton,
        &graph,
        &mut animator,
        AnimationEvalTargets {
            pose_output: &mut pose_output,
            skinning: &mut skinning,
            root_motion: Some(&mut root_motion),
            morph_weights: None,
        },
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    assert!((root_motion.translation.x - 2.0).abs() < 1e-5);
}

#[test]
fn test_evaluate_single_entity_select_outputs_selected_root_motion_delta() {
    let skeleton = make_test_skeleton(1);
    let a_id = AssetId::new();
    let b_id = AssetId::new();
    let a = make_root_motion_clip(AssetId::NIL, 2.0);
    let b = make_root_motion_clip(AssetId::NIL, 10.0);
    let server = server_with_clips(&[(a_id, a), (b_id, b)]);

    let mut layout = ParameterLayout::default();
    acacia_animation_core::engine::parameter_layout_int_names_mut(&mut layout).insert("choice".into(), 0);
    let graph = AnimationGraph3D {
        skeleton_id: AssetId::NIL,
        nodes: vec![
            GraphNode::SampleClip {
                clip: (a_id).into(),
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::SampleClip {
                clip: (b_id).into(),
                cursor_offset: 4,
                speed_param: None,
                out: 1,
            },
            GraphNode::Select {
                condition_param: 0,
                branches: vec![0, 1],
                out: 2,
            },
            GraphNode::Output { input: 2 },
        ],
        parameter_layout: layout.clone(),
        clip_references: vec![a_id, b_id],
        max_concurrent_poses: 3,
        state_size: 8,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
    assert!(animator.set_int(&acacia_animation_core::engine::animation_int_named("choice"), 0));
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData { matrices: Vec::new() };
    let mut root_motion = RootMotionDelta::default();

    evaluate_single_entity_with_outputs(
        &skeleton,
        &graph,
        &mut animator,
        AnimationEvalTargets {
            pose_output: &mut pose_output,
            skinning: &mut skinning,
            root_motion: Some(&mut root_motion),
            morph_weights: None,
        },
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    assert!((root_motion.translation.x - 1.0).abs() < 1e-5);
}

#[test]
fn test_apply_root_motion_to_transform_mode() {
    let delta = RootMotionDelta {
        translation: Vec3::new(0.0, 0.0, 2.0),
        rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
    };
    let mut transform = Transform3D::identity()
        .with_local_position(Vector3::new(1.0, 0.0, 0.0))
        .with_local_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2).to_script())
        .with_local_scale(Vector3::ONE);

    apply_root_motion_to_transform(RootMotionMode::Transform, &delta, &mut transform);

    assert!((transform.local_position().x - 3.0).abs() < 1e-5);
    assert!((transform.local_position().z - 0.0).abs() < 1e-5);
    let forward = transform.local_rotation().to_glam() * Vec3::Z;
    assert!((forward.x - 0.0).abs() < 1e-5);
    assert!((forward.z + 1.0).abs() < 1e-5);
}

#[test]
fn test_apply_root_motion_ignores_non_transform_modes() {
    let delta = RootMotionDelta {
        translation: Vec3::new(1.0, 0.0, 0.0),
        rotation: Quat::from_rotation_y(1.0),
    };
    let mut transform = Transform3D::identity();

    apply_root_motion_to_transform(RootMotionMode::None, &delta, &mut transform);

    assert_eq!(transform, Transform3D::identity());
}

#[test]
fn test_apply_root_motion_updates_global_transform_for_same_frame_rendering() {
    let delta = RootMotionDelta {
        translation: Vec3::new(3.0, 0.0, 0.0),
        rotation: Quat::IDENTITY,
    };
    let mut global = acacia_ecs::Transform3D::identity()
        .with_local_position(Vector3::ZERO)
        .with_local_rotation(Quaternion::IDENTITY)
        .with_local_scale(Vector3::ONE)
        .to_world();

    apply_root_motion_to_global(RootMotionMode::Transform, &delta, &mut global);

    assert!((global.position().x - 3.0).abs() < 1e-5);
}

#[test]
fn test_root_motion_propagates_descendant_globals_for_same_frame_rendering() {
    let mut world = World::new();
    world.register_component::<Animator3D>("Animator3D");
    world.register_component::<RootMotionDelta>("RootMotionDelta");
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<SocketAttachment3D>("SocketAttachment3D");

    let parent = world.spawn();
    world.add_component(
        parent,
        Transform3D::identity()
            .with_local_position(Vector3::ZERO)
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::splat(2.0)),
    );
    world.add_component(parent, WorldTransform3D::identity());

    let animated = world.spawn();
    let mut animator = Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default());
    animator.root_motion_mode = RootMotionMode::Transform;
    world.add_component(animated, animator);
    world.add_component(
        animated,
        RootMotionDelta {
            translation: Vec3::new(1.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
        },
    );
    world.add_component(
        animated,
        Transform3D::identity()
            .with_local_position(Vector3::new(1.0, 0.0, 0.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE),
    );
    world.add_component(animated, WorldTransform3D::identity());
    world.add_component(animated, Parent(parent));

    let child = world.spawn();
    world.add_component(
        child,
        Transform3D::identity()
            .with_local_position(Vector3::new(0.0, 0.0, 1.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE),
    );
    world.add_component(child, WorldTransform3D::identity());
    world.add_component(child, Parent(animated));

    let mut apply_root_motion = root_motion_apply::<false>.into_system();
    apply_root_motion.initialize(&mut world);
    apply_root_motion.run(&mut world);

    let mut propagate = animation_transform_propagate.into_system();
    propagate.initialize(&mut world);
    propagate.run(&mut world);

    let animated_global = world
        .get_component::<WorldTransform3D>(animated)
        .expect("animated global should be propagated");
    assert!((animated_global.position().x - 4.0).abs() < 1e-5);

    let child_global = world
        .get_component::<WorldTransform3D>(child)
        .expect("child global should be propagated");
    assert!((child_global.position().x - 4.0).abs() < 1e-5);
    assert!((child_global.position().z - 2.0).abs() < 1e-5);
}

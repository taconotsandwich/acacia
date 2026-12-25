#[test]
fn test_evaluate_single_entity_blend_space_1d_exact_match_samples_one_entry() {
    let skeleton = make_test_skeleton(1);
    let slow_id = AssetId::new();
    let mid_id = AssetId::new();
    let fast_id = AssetId::new();
    let slow = make_translation_clip(AssetId::NIL, 0.0);
    let mid = make_translation_clip(AssetId::NIL, 10.0);
    let fast = make_translation_clip(AssetId::NIL, 20.0);
    let server = server_with_clips(&[(slow_id, slow), (mid_id, mid), (fast_id, fast)]);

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
                        clip: (mid_id).into(),
                        cursor_offset: 4,
                    },
                    crate::graph::node::BlendEntry1D {
                        position: 2.0,
                        clip: (fast_id).into(),
                        cursor_offset: 8,
                    },
                ],
                param: 0,
                sync: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: layout.clone(),
        clip_references: vec![slow_id, mid_id, fast_id],
        max_concurrent_poses: 1,
        state_size: 12,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
    assert!(animator.set_float(&acacia_animation_core::engine::animation_float_named("speed"), 1.0));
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

    assert!((pose_output.local_transforms[0].translation.x - 5.0).abs() < 1e-5);
    assert_eq!(
        f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()),
        0.0
    );
    assert!(
        (f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5).abs()
            < 1e-6
    );
    assert_eq!(
        f32::from_le_bytes(animator.graph_instance.state[8..12].try_into().unwrap()),
        0.0
    );
}

#[test]
fn test_evaluate_single_entity_blend_space_2d_samples_and_blends() {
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

    assert!((pose_output.local_transforms[0].translation.x - 2.5).abs() < 1e-5);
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
fn test_evaluate_single_entity_blend_space_2d_missing_clip_holds_cursor_and_uses_rest_pose() {
    let skeleton = make_test_skeleton(1);
    let missing_id = AssetId::new();
    let loaded_id = AssetId::new();
    let loaded = make_translation_clip(AssetId::NIL, 10.0);
    let server = server_with_clips(&[(loaded_id, loaded)]);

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
                        clip: (missing_id).into(),
                        cursor_offset: 0,
                    },
                    crate::graph::node::BlendEntry2D {
                        position: [1.0, 0.0],
                        clip: (loaded_id).into(),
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
        clip_references: vec![missing_id, loaded_id],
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

    assert!((pose_output.local_transforms[0].translation.x - 2.5).abs() < 1e-5);
    assert!(
        f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()).abs() < 1e-6
    );
    assert!(
        (f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5).abs()
            < 1e-6
    );
}

#[test]
fn test_evaluate_single_entity_blend_space_2d_exact_match_samples_one_entry() {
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
    assert!(animator.set_float(&acacia_animation_core::engine::animation_float_named("x"), 1.0));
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

    assert!((pose_output.local_transforms[0].translation.x - 5.0).abs() < 1e-5);
    assert_eq!(
        f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()),
        0.0
    );
    assert!(
        (f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5).abs()
            < 1e-6
    );
}

#[test]
fn test_evaluate_single_entity_blend_space_2d_weights_three_entries() {
    let skeleton = make_test_skeleton(1);
    let a_id = AssetId::new();
    let b_id = AssetId::new();
    let c_id = AssetId::new();
    let a = make_translation_clip(AssetId::NIL, 0.0);
    let b = make_translation_clip(AssetId::NIL, 10.0);
    let c = make_translation_clip(AssetId::NIL, 20.0);
    let server = server_with_clips(&[(a_id, a), (b_id, b), (c_id, c)]);

    let mut layout = ParameterLayout::default();
    acacia_animation_core::engine::parameter_layout_float_names_mut(&mut layout).insert("x".into(), 0);
    acacia_animation_core::engine::parameter_layout_float_names_mut(&mut layout).insert("y".into(), 1);
    let graph = AnimationGraph3D {
        skeleton_id: AssetId::NIL,
        nodes: vec![
            GraphNode::BlendSpace2D {
                entries: vec![
                    crate::graph::node::BlendEntry2D {
                        position: [-1.0, 0.0],
                        clip: (a_id).into(),
                        cursor_offset: 0,
                    },
                    crate::graph::node::BlendEntry2D {
                        position: [1.0, 0.0],
                        clip: (b_id).into(),
                        cursor_offset: 4,
                    },
                    crate::graph::node::BlendEntry2D {
                        position: [0.0, 1.0],
                        clip: (c_id).into(),
                        cursor_offset: 8,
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
        clip_references: vec![a_id, b_id, c_id],
        max_concurrent_poses: 1,
        state_size: 12,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
    assert!(animator.set_float(&acacia_animation_core::engine::animation_float_named("x"), 0.0));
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

    assert!((pose_output.local_transforms[0].translation.x - 5.0).abs() < 1e-5);
}

#[test]
fn test_evaluate_single_entity_blend_space_2d_far_parameters_still_normalize_weights() {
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
    assert!(animator.set_float(&acacia_animation_core::engine::animation_float_named("x"), 10_000.0));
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

    let left_weight = 1.0 / (10_000.0_f32 * 10_000.0);
    let right_distance = 9_999.0_f32;
    let right_weight = 1.0 / (right_distance * right_distance);
    let expected = 5.0 * right_weight / (left_weight + right_weight);
    assert!((pose_output.local_transforms[0].translation.x - expected).abs() < 1e-5);
}

#[test]
fn test_evaluate_single_entity_blend_space_1d_missing_clip_holds_cursor_and_uses_rest_pose() {
    let skeleton = make_test_skeleton(1);
    let missing_id = AssetId::new();
    let loaded_id = AssetId::new();
    let loaded = make_translation_clip(AssetId::NIL, 10.0);
    let server = server_with_clips(&[(loaded_id, loaded)]);

    let mut layout = ParameterLayout::default();
    acacia_animation_core::engine::parameter_layout_float_names_mut(&mut layout).insert("speed".into(), 0);
    let graph = AnimationGraph3D {
        skeleton_id: AssetId::NIL,
        nodes: vec![
            GraphNode::BlendSpace1D {
                entries: vec![
                    crate::graph::node::BlendEntry1D {
                        position: 0.0,
                        clip: (missing_id).into(),
                        cursor_offset: 0,
                    },
                    crate::graph::node::BlendEntry1D {
                        position: 1.0,
                        clip: (loaded_id).into(),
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
        clip_references: vec![missing_id, loaded_id],
        max_concurrent_poses: 1,
        state_size: 8,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
    assert!(animator.set_float(&acacia_animation_core::engine::animation_float_named("speed"), 0.5));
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

    assert!((pose_output.local_transforms[0].translation.x - 2.5).abs() < 1e-5);
    assert!(
        f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()).abs() < 1e-6
    );
    assert!(
        (f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5).abs()
            < 1e-6
    );
}

#[test]
fn test_evaluate_single_entity_blend_space_1d_sync_samples_and_advances_cursors() {
    let skeleton = make_test_skeleton(1);
    let slow_id = AssetId::new();
    let fast_id = AssetId::new();
    let slow = make_translation_clip(AssetId::NIL, 0.0);
    let fast = make_translation_clip(AssetId::NIL, 10.0);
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
                sync: Some(SyncGroupConfig {
                    group_name: "locomotion".into(),
                    marker_based: false,
                }),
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

#[test]
fn test_evaluate_single_entity_produces_valid_pose() {
    let skeleton = make_test_skeleton(3);
    let graph = make_simple_graph();
    let layout = &graph.parameter_layout;

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, layout);
    let mut pose_output = PoseOutput::new(3);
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

    // With no loaded clip asset, SampleClip falls back to the rest pose.
    assert_eq!(pose_output.local_transforms.len(), 3);
    for (i, bt) in pose_output.local_transforms.iter().enumerate() {
        assert_eq!(
            *bt, skeleton.rest_pose[i],
            "bone {i} should match rest pose"
        );
    }

    // Skinning matrices should be computed.
    assert_eq!(skinning.matrices.len(), 3);
}

#[test]
fn test_evaluate_single_entity_samples_loaded_clip() {
    let skeleton = make_test_skeleton(2);
    let clip_id = AssetId::new();
    let clip = make_translation_clip(clip_id, 6.0);
    let graph = AnimationGraph {
        skeleton_id: AssetId::NIL,
        nodes: vec![
            GraphNode::SampleClip {
                clip_id,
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
    let mut server = AssetServer::new();
    server.register_loader(AnimationClipLoader3D);
    let bytes = crate::asset_codec::encode(&clip).expect("serialize clip");
    let handle = server.load_from_bytes::<AnimationClip3D>(clip_id, &bytes);
    assert_eq!(handle.state(), HandleState::Loaded);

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

    assert!((pose_output.local_transforms[0].translation.x - 3.0).abs() < 1e-5);
    assert_eq!(pose_output.local_transforms[1], skeleton.rest_pose[1]);
    assert_eq!(skinning.matrices.len(), 2);
}

#[test]
fn test_evaluate_single_entity_blends_morph_weights_from_output_graph() {
    let skeleton = make_test_skeleton(1);
    let clip_a_id = AssetId::new();
    let clip_b_id = AssetId::new();
    let mut clip_a = make_translation_clip(clip_a_id, 0.0);
    let mut clip_b = make_translation_clip(clip_b_id, 0.0);
    clip_a.morph_tracks.push(MorphTrack {
        target_name: "Smile".to_string(),
        weights: AnimationCurve::new(
            vec![keyframe(0.0, 0.2_f32), keyframe(1.0, 0.2_f32)],
            InterpolationMode::Linear,
        ),
    });
    clip_b.morph_tracks.push(MorphTrack {
        target_name: "Smile".to_string(),
        weights: AnimationCurve::new(
            vec![keyframe(0.0, 1.0_f32), keyframe(1.0, 1.0_f32)],
            InterpolationMode::Linear,
        ),
    });
    let server = server_with_clips(&[clip_a, clip_b]);
    let mut layout = ParameterLayout::default();
    layout.float_names.insert("blend".to_string(), 0);
    let graph = AnimationGraph {
        skeleton_id: AssetId::NIL,
        nodes: vec![
            GraphNode::SampleClip {
                clip_id: clip_a_id,
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::SampleClip {
                clip_id: clip_b_id,
                cursor_offset: 4,
                speed_param: None,
                out: 1,
            },
            GraphNode::Blend {
                a: 0,
                b: 1,
                alpha_param: 0,
                out: 2,
            },
            GraphNode::Output { input: 2 },
        ],
        parameter_layout: layout.clone(),
        clip_references: vec![clip_a_id, clip_b_id],
        max_concurrent_poses: 3,
        state_size: 8,
        state_metadata: Vec::new(),
    };
    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
    animator.parameters.floats[0] = 0.25;
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let mut morph_weights = MorphWeights::default();

    evaluate_single_entity_with_outputs(
        &skeleton,
        &graph,
        &mut animator,
        AnimationEvalTargets {
            pose_output: &mut pose_output,
            skinning: &mut skinning,
            root_motion: None,
            morph_weights: Some(&mut morph_weights),
        },
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    let weight = morph_weights.get_weight("Smile");
    assert!((weight - 0.4).abs() < 1e-5);
}

#[test]
fn sampled_zero_morph_weight_is_retained_as_an_override() {
    let clip_id = AssetId::new();
    let mut clip = make_translation_clip(clip_id, 0.0);
    clip.morph_tracks.push(MorphTrack {
        target_name: "borelo".to_string(),
        weights: AnimationCurve::new(
            vec![keyframe(0.0, 0.0_f32), keyframe(1.0, 0.0_f32)],
            InterpolationMode::Linear,
        ),
    });
    let server = server_with_clips(&[clip]);
    let mut weights = MorphWeights::default();
    let mut combined = HashMap::new();

    apply_sampled_clip_morph_tracks(
        Some(&mut weights),
        &[SampledClipRange {
            clip_id,
            previous_cursor: 0.0,
            cursor: 0.5,
            weight: 1.0,
        }],
        Some(&server),
        &mut combined,
    );

    assert_eq!(weights.weights, vec![("borelo".to_string(), 0.0)]);
}

#[test]
fn test_accumulate_morph_deltas_uses_named_weights() {
    let morphs = MorphTargetData {
        vertex_count: 2,
        targets: vec![
            MorphTarget {
                name: "Smile".to_string(),
                default_weight: 0.0,
                position_deltas: vec![[1.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
                normal_deltas: vec![[0.0, 0.5, 0.0], [0.0, 0.0, 0.5]],
            },
            MorphTarget {
                name: "Blink".to_string(),
                default_weight: 0.0,
                position_deltas: vec![[0.0, 0.0, 4.0], [0.0, 0.0, 8.0]],
                normal_deltas: vec![[0.0, 0.0, 0.0], [0.0, 0.0, 0.0]],
            },
        ],
    };
    let mut weights = MorphWeights::new();
    weights.set_weight("Smile", 0.25);
    weights.set_weight("Blink", 0.5);

    let (positions, normals) = accumulate_morph_deltas(&morphs, &weights, 2).unwrap();

    assert_eq!(positions[0], [0.25, 0.0, 2.0]);
    assert_eq!(positions[1], [0.0, 0.5, 4.0]);
    assert_eq!(normals[0], [0.0, 0.125, 0.0]);
    assert_eq!(normals[1], [0.0, 0.0, 0.125]);
}

#[test]
fn test_evaluate_single_entity_updates_animation_tags_from_sampled_clips() {
    let skeleton = make_test_skeleton(1);
    let clip_id = AssetId::new();
    let mut clip = make_translation_clip(clip_id, 4.0);
    clip.tags.push(AnimationTag {
        name: "attack".to_string(),
        start_time: 0.25,
        end_time: 0.75,
        payload: TagPayload::None,
    });
    let server = server_with_clips(&[clip]);
    let graph = AnimationGraph {
        skeleton_id: AssetId::NIL,
        nodes: vec![
            GraphNode::SampleClip {
                clip_id,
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
    assert!(animator.is_tag_active("attack"));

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
    assert!(!animator.is_tag_active("attack"));
}

#[test]
fn test_runtime_montage_tags_root_motion_and_pose_integrate() {
    let skeleton = make_test_skeleton(1);
    let source_id = AssetId::new();
    let montage_clip_id = AssetId::new();
    let montage_id = AssetId::new();
    let source = make_translation_clip(source_id, 0.0);
    let mut montage_clip = make_root_motion_clip(montage_clip_id, 4.0);
    montage_clip.tracks.push(BoneTrack {
        bone_index: 0,
        translations: AnimationCurve::new(
            vec![
                keyframe(0.0, Vec3::ZERO),
                keyframe(1.0, Vec3::new(4.0, 0.0, 0.0)),
            ],
            InterpolationMode::Linear,
        ),
        rotations: AnimationCurve::new(
            vec![keyframe(0.0, Quat::IDENTITY), keyframe(1.0, Quat::IDENTITY)],
            InterpolationMode::Linear,
        ),
        scales: AnimationCurve::new(
            vec![keyframe(0.0, Vec3::ONE), keyframe(1.0, Vec3::ONE)],
            InterpolationMode::Linear,
        ),
    });
    montage_clip.tags.push(AnimationTag {
        name: "attack".to_string(),
        start_time: 0.25,
        end_time: 0.75,
        payload: TagPayload::None,
    });
    let montage = Montage {
        slot: "UpperBody".to_string(),
        sections: vec![MontageSection {
            name: "Attack".to_string(),
            clip_id: montage_clip_id,
            clip_start: 0.0,
            clip_end: 1.0,
            next_section: None,
            speed: 1.0,
        }],
        duration: 1.0,
        blend_in: BlendParams {
            duration: 0.0,
            curve: BlendCurve::Linear,
        },
        blend_out: BlendParams {
            duration: 0.0,
            curve: BlendCurve::Linear,
        },
        blend_out_trigger: 0.0,
        root_motion: true,
        tags: Vec::new(),
    };

    let mut server = AssetServer::new();
    server.register_loader(AnimationClipLoader3D);
    server.register_loader(MontageLoader);
    add_asset_catalog(
        &mut server,
        &[
            (
                "project://assets/clips/source.acaciadata",
                source_id,
                "acacia.animation3d.animationclip3d",
            ),
            (
                "project://assets/clips/montage.acaciadata",
                montage_clip_id,
                "acacia.animation3d.animationclip3d",
            ),
            (
                "project://assets/montages/attack.acaciadata",
                montage_id,
                "acacia.animation3d.montage",
            ),
        ],
    );
    for clip in [&source, &montage_clip] {
        let bytes = crate::asset_codec::encode(clip).expect("serialize clip");
        let handle = server.load_from_bytes::<AnimationClip3D>(clip.skeleton_id, &bytes);
        assert_eq!(handle.state(), HandleState::Loaded);
    }
    let montage_bytes = crate::asset_codec::encode(&montage).expect("serialize montage");
    let montage_handle = server.load_from_bytes::<Montage>(montage_id, &montage_bytes);
    server.process_dependencies();
    assert_eq!(montage_handle.state(), HandleState::Loaded);

    let graph = AnimationGraph {
        skeleton_id: AssetId::NIL,
        nodes: vec![
            GraphNode::SampleClip {
                clip_id: source_id,
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::MontageSlot {
                slot_name: "UpperBody".to_string(),
                source: 0,
                out: 1,
                mask: None,
            },
            GraphNode::Output { input: 1 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![source_id, montage_clip_id],
        max_concurrent_poses: 2,
        state_size: 4,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
    animator.play_montage(&montage, montage_id, 1.0);
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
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

    assert!(animator.is_tag_active("attack"));
    assert!((pose_output.local_transforms[0].translation.x - 2.0).abs() < 1e-5);
    assert!((root_motion.translation.x - 2.0).abs() < 1e-5);
}

#[test]
fn test_runtime_motion_match_uses_lod_query_rate() {
    let skeleton = make_test_skeleton(1);
    let clip_id = AssetId::new();
    let db_id = AssetId::new();
    let clip = make_translation_clip(clip_id, 4.0);
    let database = MotionDatabase {
        skeleton_id: AssetId::NIL,
        clip_ids: vec![clip_id],
        pose_features: vec![PoseFeature::default()],
        trajectory_features: vec![TrajectoryFeature::default()],
        clip_indices: vec![0],
        clip_times: vec![0.0],
        tags: vec![0],
        tag_names: Vec::new(),
        sample_rate: 30.0,
        frame_count: 1,
    };

    let mut server = AssetServer::new();
    server.register_loader(AnimationClipLoader3D);
    server.register_loader(MotionDatabaseLoader);
    add_asset_catalog(
        &mut server,
        &[
            (
                "project://assets/clips/motion.acaciadata",
                clip_id,
                "acacia.animation3d.animationclip3d",
            ),
            (
                "project://assets/motion/database.acaciadata",
                db_id,
                "acacia.animation3d.motiondatabase",
            ),
        ],
    );
    let clip_bytes = crate::asset_codec::encode(&clip).expect("serialize clip");
    let clip_handle = server.load_from_bytes::<AnimationClip3D>(clip_id, &clip_bytes);
    assert_eq!(clip_handle.state(), HandleState::Loaded);
    let database_bytes = crate::asset_codec::encode(&database).expect("serialize motion database");
    let database_handle = server.load_from_bytes::<MotionDatabase>(db_id, &database_bytes);
    server.process_dependencies();
    assert_eq!(database_handle.state(), HandleState::Loaded);

    let graph = AnimationGraph {
        skeleton_id: AssetId::NIL,
        nodes: vec![
            GraphNode::MotionMatch {
                db_id,
                config: MotionMatchConfig {
                    pose_weight: 1.0,
                    trajectory_weight: 1.0,
                    query_rate: 1,
                    inertialize_duration: 0.0,
                    change_threshold: 0.0,
                    async_queries: false,
                },
                state_offset: 0,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![clip_id],
        max_concurrent_poses: 1,
        state_size: 16,
        state_metadata: Vec::new(),
    };
    let lod_config = MotionMatchLodConfig {
        lod0_query_rate: 1,
        lod1_query_rate: 4,
        lod2_fallback: true,
    };
    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let mut evaluation_scratch = AnimationEntityEvaluationScratch::default();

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
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
        AnimationRuntimeInputs {
            physics_world: None,
            entity_global: None,
            tag_events: None,
            motion_match_lod_level: 1,
            motion_match_lod_config: Some(&lod_config),
            motion_match_async_queries: None,
            scratch: &mut evaluation_scratch,
        },
    );

    let query_counter = u16::from_le_bytes([
        animator.graph_instance.state[14],
        animator.graph_instance.state[15],
    ]);
    assert_eq!(query_counter, 3);
    assert!((pose_output.local_transforms[0].translation.x - 2.0).abs() < 1e-5);
}

#[test]
fn test_evaluate_single_entity_keeps_raw_cursor_for_pingpong_clip() {
    let skeleton = make_test_skeleton(1);
    let clip_id = AssetId::new();
    let mut clip = make_translation_clip(clip_id, 10.0);
    clip.loop_mode = LoopMode::PingPong;
    let graph = AnimationGraph {
        skeleton_id: AssetId::NIL,
        nodes: vec![
            GraphNode::SampleClip {
                clip_id,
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
    let mut server = AssetServer::new();
    server.register_loader(AnimationClipLoader3D);
    let bytes = crate::asset_codec::encode(&clip).expect("serialize clip");
    let handle = server.load_from_bytes::<AnimationClip3D>(clip_id, &bytes);
    assert_eq!(handle.state(), HandleState::Loaded);

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
    let mut pose_output = PoseOutput::new(1);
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
            dt: 1.25,
            asset_server: Some(&server),
        },
        entity,
    );

    let cursor_bytes: [u8; 4] = animator.graph_instance.state[0..4].try_into().unwrap();
    let cursor = f32::from_le_bytes(cursor_bytes);
    assert!((cursor - 1.25).abs() < 1e-6);
    assert!((pose_output.local_transforms[0].translation.x - 7.5).abs() < 1e-5);
}

#[test]
fn settled_static_graph_waits_for_parameter_revision() {
    let skeleton = make_test_skeleton(1);
    let mut layout = ParameterLayout::default();
    layout.vec3_names.insert("target".to_string(), 0);
    let graph = AnimationGraph {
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
            physics_world: None,
            entity_global: None,
            tag_events: None,
            motion_match_lod_level: 0,
            motion_match_lod_config: None,
            motion_match_async_queries: None,
            scratch: &mut scratch,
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
    let animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
    let mut scratch = AnimationEntityEvaluationScratch::default();

    scratch.finish_evaluation(&skeleton, &graph, &animator, false);

    assert!(scratch.needs_evaluation(&skeleton, &graph, &animator));
}

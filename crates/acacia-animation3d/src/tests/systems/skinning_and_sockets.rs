#[test]
fn skinning_matrices_are_rebased_out_of_animated_mesh_ancestor_space() {
    let mut world = World::new();
    world.register_component::<PoseOutput>("PoseOutput");
    world.register_component::<Animator3D>("Animator3D");
    world.register_component::<SkeletonRef>("SkeletonRef");
    world.register_component::<SkinRef>("SkinRef");
    world.register_component::<TransformAnimationTarget3D>("TransformAnimationTarget3D");
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<MorphWeights>("MorphWeights");
    world.register_component::<MorphTargetRef>("MorphTargetRef");
    world.register_component::<SkinningData>("SkinningData");
    world.insert_resource(AnimationControllerOutputCache::default());

    let controller = world.spawn();
    world.add_component(
        controller,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), make_test_skeleton(1)),
        },
    );
    world.add_component(
        controller,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    world.add_component(
        controller,
        PoseOutput {
            local_transforms: vec![BoneTransform {
                translation: Vec3::new(4.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            }],
        },
    );
    let controller_skin_matrix = Mat4::from_translation(Vec3::new(4.0, 2.0, 0.0));
    world.add_component(
        controller,
        SkinningData {
            matrices: vec![controller_skin_matrix],
        },
    );

    let animated_ancestor = world.spawn();
    world.add_component(animated_ancestor, Parent(controller));
    world.add_component(
        animated_ancestor,
        TransformAnimationTarget3D {
            bone_index: 0,
            import_scale: 2.0,
        },
    );
    world.add_component(animated_ancestor, Transform3D::identity());

    let mesh = world.spawn();
    world.add_component(mesh, Parent(animated_ancestor));
    world.add_component(
        mesh,
        Transform3D::identity()
            .with_local_position(Vector3::new(0.0, 0.0, 3.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE),
    );
    world.add_component(mesh, SkinningData { matrices: Vec::new() });
    world.add_component(
        mesh,
        SkinRef {
            skin: Handle::new(AssetId::NIL),
        },
    );

    let mut collect = collect_animation_controller_outputs.into_system();
    collect.initialize(&mut world);
    collect.run(&mut world);

    let mut apply = apply_transform_animation_targets.into_system();
    apply.initialize(&mut world);
    apply.run(&mut world);

    let ancestor_model = local_transform_to_mat4(*world.get_component::<Transform3D>(animated_ancestor).unwrap());
    let mesh_local = local_transform_to_mat4(*world.get_component::<Transform3D>(mesh).unwrap());
    let copied_skin_matrix = world.get_component::<SkinningData>(mesh).unwrap().matrices[0];
    let draw_result = ancestor_model * mesh_local * copied_skin_matrix;

    assert_mat4_approx_eq(draw_result, Mat4::from_scale(Vec3::splat(2.0)) * controller_skin_matrix);
    assert!(
        (draw_result.transform_point3(Vec3::ZERO)
            - (ancestor_model * mesh_local * controller_skin_matrix).transform_point3(Vec3::ZERO))
        .length()
            > 1.0,
        "regression setup must distinguish rebased skinning from the double-applied result"
    );
}

#[test]
fn unchanged_controller_outputs_reuse_snapshot_allocations() {
    let mut world = World::new();
    world.register_component::<PoseOutput>("PoseOutput");
    world.register_component::<Animator3D>("Animator3D");
    world.register_component::<SkeletonRef>("SkeletonRef");
    world.register_component::<MorphWeights>("MorphWeights");
    world.register_component::<SkinningData>("SkinningData");
    world.insert_resource(AnimationControllerOutputCache::default());

    let controller = world.spawn();
    world.add_component(
        controller,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), make_test_skeleton(1)),
        },
    );
    world.add_component(
        controller,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    world.add_component(controller, PoseOutput::new(1));
    world.add_component(
        controller,
        MorphWeights {
            weights: vec![("Smile".to_string(), 0.5)],
        },
    );
    world.add_component(
        controller,
        SkinningData {
            matrices: vec![Mat4::IDENTITY],
        },
    );

    let mut collect = collect_animation_controller_outputs.into_system();
    collect.initialize(&mut world);
    collect.run(&mut world);
    let first = {
        let cache = world.resource::<AnimationControllerOutputCache>();
        let snapshot = cache.controllers.get(&controller).unwrap();
        (
            snapshot.pose.as_ptr(),
            snapshot.morph_weights.as_ref().unwrap().weights.as_ptr(),
            snapshot.skinning_matrices.as_ref().unwrap().as_ptr(),
        )
    };

    collect.run(&mut world);
    let second = {
        let cache = world.resource::<AnimationControllerOutputCache>();
        let snapshot = cache.controllers.get(&controller).unwrap();
        (
            snapshot.pose.as_ptr(),
            snapshot.morph_weights.as_ref().unwrap().weights.as_ptr(),
            snapshot.skinning_matrices.as_ref().unwrap().as_ptr(),
        )
    };

    assert_eq!(first, second);
}

#[test]
fn scoped_morph_weights_do_not_cross_animate_same_named_mesh_targets() {
    let controller_weights = vec![
        (scoped_morph_target_name(3, "Smile"), 0.25),
        (scoped_morph_target_name(7, "Smile"), 0.75),
        ("Global".to_string(), 0.5),
    ];

    assert_eq!(
        morph_weights_for_target(&controller_weights, Some(3)),
        vec![("Smile".to_string(), 0.25), ("Global".to_string(), 0.5)]
    );
    assert_eq!(
        morph_weights_for_target(&controller_weights, Some(7)),
        vec![("Smile".to_string(), 0.75), ("Global".to_string(), 0.5)]
    );
}

#[test]
fn controller_morph_weights_overlay_authored_defaults() {
    let morphs = MorphTargetData {
        vertex_count: 0,
        targets: vec![MorphTarget {
            name: "borelo".to_string(),
            default_weight: 1.0,
            position_deltas: Vec::new(),
            normal_deltas: Vec::new(),
        }],
    };

    assert_eq!(
        resolve_morph_weights(Some(&morphs), &[], None),
        vec![("borelo".to_string(), 1.0)]
    );
    assert!(resolve_morph_weights(Some(&morphs), &[("borelo".to_string(), 0.0)], None,).is_empty());
    assert_eq!(
        resolve_morph_weights(Some(&morphs), &[("borelo".to_string(), 0.25)], None,),
        vec![("borelo".to_string(), 0.25)]
    );
}

#[test]
fn test_update_socket_attachments_writes_bone_global_transform() {
    let mut world = World::new();
    world.register_component::<SkeletonRef>("SkeletonRef");
    world.register_component::<PoseOutput>("PoseOutput");
    world.register_component::<SocketAttachment3D>("SocketAttachment3D");
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<Parent>("Parent");
    world.insert_resource(SocketAttachmentCache::default());

    let skeleton_id = AssetId::new();
    let skeleton = make_test_skeleton(2);
    let skeleton_entity = world.spawn();
    world.add_component(
        skeleton_entity,
        SkeletonRef {
            skeleton: loaded_handle(skeleton_id, skeleton.clone()),
        },
    );
    world.add_component(
        skeleton_entity,
        PoseOutput {
            local_transforms: vec![
                BoneTransform {
                    translation: Vec3::new(1.0, 0.0, 0.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
                BoneTransform {
                    translation: Vec3::new(0.0, 2.0, 0.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            ],
        },
    );
    world.add_component(
        skeleton_entity,
        Transform3D::identity()
            .with_local_position(Vector3::new(12.0, 0.0, 0.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE),
    );
    world.add_component(
        skeleton_entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(10.0, 0.0, 0.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE)
            .to_world(),
    );

    let socket_entity = world.spawn();
    world.add_component(
        socket_entity,
        SocketAttachment3D {
            skeleton_entity,
            bone_index: 1,
            local_offset: BoneTransform {
                translation: Vec3::new(0.0, 0.0, 3.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        },
    );
    world.add_component(socket_entity, WorldTransform3D::identity());

    let child_entity = world.spawn();
    world.add_component(
        child_entity,
        Transform3D::identity()
            .with_local_position(Vector3::new(0.0, 0.0, 4.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE),
    );
    world.add_component(child_entity, WorldTransform3D::identity());
    world.add_component(child_entity, Parent(socket_entity));

    let mut collect_sources = collect_socket_attachment_sources.into_system();
    collect_sources.initialize(&mut world);
    collect_sources.run(&mut world);

    let mut update_sockets = update_socket_attachments.into_system();
    update_sockets.initialize(&mut world);
    update_sockets.run(&mut world);

    let mut propagate = animation_transform_propagate.into_system();
    propagate.initialize(&mut world);
    propagate.run(&mut world);

    let global = world
        .get_component::<WorldTransform3D>(socket_entity)
        .expect("socket global transform should be written");
    assert!((global.position().x - 13.0).abs() < 1e-5);
    assert!((global.position().y - 2.0).abs() < 1e-5);
    assert!((global.position().z - 3.0).abs() < 1e-5);

    let child_global = world
        .get_component::<WorldTransform3D>(child_entity)
        .expect("socket child global transform should be propagated");
    assert!((child_global.position().x - 13.0).abs() < 1e-5);
    assert!((child_global.position().y - 2.0).abs() < 1e-5);
    assert!((child_global.position().z - 7.0).abs() < 1e-5);
}

#[test]
fn sources_are_only_kept_while_a_node_is_attached() {
    let mut world = World::new();
    world.register_component::<SkeletonRef>("SkeletonRef");
    world.register_component::<PoseOutput>("PoseOutput");
    world.register_component::<SocketAttachment3D>("SocketAttachment3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.insert_resource(SocketAttachmentCache::default());
    let at_rest = BoneTransform {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };
    let skeleton_entity = world.spawn();
    world.add_component(
        skeleton_entity,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), make_test_skeleton(1)),
        },
    );
    world.add_component(
        skeleton_entity,
        PoseOutput {
            local_transforms: vec![at_rest],
        },
    );
    world.add_component(skeleton_entity, WorldTransform3D::identity());
    let mut collect = collect_socket_attachment_sources.into_system();
    collect.initialize(&mut world);
    let mut sources = |world: &mut World| {
        collect.run(world);
        let cache = world.resource::<SocketAttachmentCache>();
        cache.sources.keys().copied().collect::<Vec<_>>()
    };
    assert_eq!(sources(&mut world), []);

    let node = world.spawn();
    world.add_component(
        node,
        SocketAttachment3D {
            skeleton_entity,
            bone_index: 0,
            local_offset: at_rest,
        },
    );
    assert_eq!(sources(&mut world), [skeleton_entity]);

    world.remove_component::<SocketAttachment3D>(node);
    assert_eq!(sources(&mut world), []);
}

#[test]
fn test_update_socket_attachments_resolves_chained_socket_sources() {
    let mut world = World::new();
    world.register_component::<SkeletonRef>("SkeletonRef");
    world.register_component::<PoseOutput>("PoseOutput");
    world.register_component::<SocketAttachment3D>("SocketAttachment3D");
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<Parent>("Parent");
    world.insert_resource(SocketAttachmentCache::default());

    let character_skeleton = make_test_skeleton(1);
    let character = world.spawn();
    world.add_component(
        character,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), character_skeleton.clone()),
        },
    );
    world.add_component(
        character,
        PoseOutput {
            local_transforms: vec![BoneTransform {
                translation: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            }],
        },
    );
    world.add_component(
        character,
        Transform3D::identity()
            .with_local_position(Vector3::new(10.0, 0.0, 0.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE),
    );
    world.add_component(character, WorldTransform3D::identity());

    let weapon_skeleton = make_test_skeleton(1);
    let weapon = world.spawn();
    world.add_component(
        weapon,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), weapon_skeleton.clone()),
        },
    );
    world.add_component(
        weapon,
        PoseOutput {
            local_transforms: vec![BoneTransform {
                translation: Vec3::new(0.0, 2.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            }],
        },
    );
    world.add_component(
        weapon,
        SocketAttachment3D {
            skeleton_entity: character,
            bone_index: 0,
            local_offset: BoneTransform {
                translation: Vec3::new(0.0, 0.0, 3.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        },
    );
    world.add_component(weapon, WorldTransform3D::identity());

    let muzzle = world.spawn();
    world.add_component(
        muzzle,
        SocketAttachment3D {
            skeleton_entity: weapon,
            bone_index: 0,
            local_offset: BoneTransform {
                translation: Vec3::new(0.0, 0.0, 4.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        },
    );
    world.add_component(muzzle, WorldTransform3D::identity());

    let mut collect_sources = collect_socket_attachment_sources.into_system();
    collect_sources.initialize(&mut world);
    collect_sources.run(&mut world);

    let mut update_sockets = update_socket_attachments.into_system();
    update_sockets.initialize(&mut world);
    update_sockets.run(&mut world);

    let weapon_global = world
        .get_component::<WorldTransform3D>(weapon)
        .expect("weapon socket global should be written");
    assert!((weapon_global.position().x - 11.0).abs() < 1e-5);
    assert!(weapon_global.position().y.abs() < 1e-5);
    assert!((weapon_global.position().z - 3.0).abs() < 1e-5);

    let muzzle_global = world
        .get_component::<WorldTransform3D>(muzzle)
        .expect("muzzle socket global should be written");
    assert!((muzzle_global.position().x - 11.0).abs() < 1e-5);
    assert!((muzzle_global.position().y - 2.0).abs() < 1e-5);
    assert!((muzzle_global.position().z - 7.0).abs() < 1e-5);
}

#[test]
fn test_evaluate_single_entity_blend_space_1d_samples_and_blends() {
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
    assert!((f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()) - 0.5).abs() < 1e-6);
    assert!((f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5).abs() < 1e-6);
}

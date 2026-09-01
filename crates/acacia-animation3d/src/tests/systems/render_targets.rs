#[test]
fn test_clear_root_motion_resets_previous_delta() {
    let mut delta = RootMotionDelta {
        translation: Vec3::new(3.0, 0.0, 0.0),
        rotation: Quat::from_rotation_y(0.5),
    };
    let mut maybe_delta = Some(&mut delta);

    clear_root_motion(&mut maybe_delta);

    assert_eq!(delta.translation, Vec3::ZERO);
    assert_eq!(delta.rotation, Quat::IDENTITY);
}

#[test]
fn missing_skin_clears_stale_skinned_renderer_output() {
    let mut world = World::new();
    world.register_component::<SkinRef>("SkinRef");
    world.register_component::<SkinningData>("SkinningData");
    world.register_component::<SkinnedMeshRenderer3D>("SkinnedMeshRenderer3D");
    world.insert_resource(AssetServer::new());

    let entity = world.spawn();
    world.add_component(
        entity,
        SkinRef {
            skin: Handle::new(AssetId::new()),
        },
    );
    world.add_component(
        entity,
        SkinningData {
            matrices: vec![Mat4::IDENTITY],
        },
    );
    let mut renderer = SkinnedMeshRenderer3D::default();
    renderer.set_skinning(vec![Mat4::IDENTITY], vec![Default::default()]);
    world.add_component(entity, renderer);

    let mut sync = sync_skinned_mesh_renderers.into_system();
    sync.initialize(&mut world);
    sync.run(&mut world);

    let renderer = world.get_component::<SkinnedMeshRenderer3D>(entity).unwrap();
    assert!(renderer.skin_matrices().is_empty());
    assert!(renderer.influences().is_empty());
}

#[test]
fn missing_morph_asset_clears_stale_skinned_morph_output() {
    let mut world = World::new();
    world.register_component::<MorphTargetRef>("MorphTargetRef");
    world.register_component::<MorphWeights>("MorphWeights");
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    world.register_component::<SkinnedMeshRenderer3D>("SkinnedMeshRenderer3D");
    world.insert_resource(AssetServer::new());
    world.insert_resource(SkinnedMorphSyncCache::default());

    let entity = world.spawn();
    world.add_component(
        entity,
        MorphTargetRef {
            morphs: Handle::new(AssetId::new()),
        },
    );
    world.add_component(
        entity,
        MorphWeights {
            weights: vec![("Smile".to_string(), 1.0)],
        },
    );
    world.add_component(
        entity,
        MeshFilter3D {
            mesh: Handle::new(AssetId::NIL),
            lod_meshes: Vec::new(),
        },
    );
    let mut renderer = SkinnedMeshRenderer3D::default();
    renderer.set_morph_deltas(vec![[1.0, 0.0, 0.0]], vec![[0.0, 1.0, 0.0]]);
    world.add_component(entity, renderer);

    let mut sync = sync_morph_targets_to_render.into_system();
    sync.initialize(&mut world);
    sync.run(&mut world);

    let renderer = world.get_component::<SkinnedMeshRenderer3D>(entity).unwrap();
    assert!(renderer.morph_position_deltas().is_empty());
    assert!(renderer.morph_normal_deltas().is_empty());
}

#[test]
fn unchanged_skinned_morph_inputs_reuse_sync_snapshot() {
    let mut world = World::new();
    world.register_component::<MorphTargetRef>("MorphTargetRef");
    world.register_component::<MorphWeights>("MorphWeights");
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    world.register_component::<SkinnedMeshRenderer3D>("SkinnedMeshRenderer3D");
    world.insert_resource(AssetServer::new());
    world.insert_resource(SkinnedMorphSyncCache::default());

    let entity = world.spawn();
    world.add_component(
        entity,
        MorphTargetRef {
            morphs: loaded_handle(
                AssetId::new(),
                MorphTargetData {
                    vertex_count: 1,
                    targets: vec![MorphTarget {
                        name: "Smile".to_string(),
                        default_weight: 0.0,
                        position_deltas: vec![[1.0, 0.0, 0.0]],
                        normal_deltas: vec![[0.0, 1.0, 0.0]],
                    }],
                },
            ),
        },
    );
    world.add_component(
        entity,
        MorphWeights {
            weights: vec![("Smile".to_string(), 0.5)],
        },
    );
    world.add_component(
        entity,
        MeshFilter3D {
            mesh: Handle::new(AssetId::NIL),
            lod_meshes: Vec::new(),
        },
    );
    world.add_component(entity, SkinnedMeshRenderer3D::default());

    let mut sync = sync_morph_targets_to_render.into_system();
    sync.initialize(&mut world);
    sync.run(&mut world);
    let first = {
        let cache = world.resource::<SkinnedMorphSyncCache>();
        let state = cache.entries.get(&entity).unwrap();
        let renderer = world.get_component::<SkinnedMeshRenderer3D>(entity).unwrap();
        (
            state.weights.as_ptr(),
            renderer.morph_position_deltas().as_ptr(),
            renderer.morph_revision(),
        )
    };

    sync.run(&mut world);
    let second = {
        let cache = world.resource::<SkinnedMorphSyncCache>();
        let state = cache.entries.get(&entity).unwrap();
        let renderer = world.get_component::<SkinnedMeshRenderer3D>(entity).unwrap();
        (
            state.weights.as_ptr(),
            renderer.morph_position_deltas().as_ptr(),
            renderer.morph_revision(),
        )
    };

    assert_eq!(first, second);
}

#[test]
fn static_morph_override_replaces_and_destroys_previous_gpu_buffer() {
    let mut app = App::new();
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu);
    acacia_gpu_test_support::report_gpu_facts(&app.world.resource::<acacia_gpu::GpuDevice>());
    app.world
        .register_component::<MorphTargetRef>("MorphTargetRef");
    app.world.register_component::<MorphWeights>("MorphWeights");
    app.world.register_component::<MeshFilter3D>("MeshFilter3D");
    app.world.insert_resource(AssetServer::new());
    app.world.insert_resource(MeshVertexOverrideStore::new());
    app.world.insert_resource(SkinnedMorphSyncCache::default());

    let mesh = acacia_mesh::cube_mesh();
    let vertex_count = mesh.vertex_count() as usize;
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        MorphTargetRef {
            morphs: loaded_handle(
                AssetId::new(),
                MorphTargetData {
                    vertex_count: vertex_count as u32,
                    targets: vec![MorphTarget {
                        name: "Smile".to_string(),
                        default_weight: 0.0,
                        position_deltas: vec![[0.1, 0.0, 0.0]; vertex_count],
                        normal_deltas: vec![[0.0, 0.0, 0.0]; vertex_count],
                    }],
                },
            ),
        },
    );
    app.world.add_component(
        entity,
        MorphWeights {
            weights: vec![("Smile".to_string(), 1.0)],
        },
    );
    app.world.add_component(
        entity,
        MeshFilter3D {
            mesh: loaded_handle(AssetId::new(), mesh),
            lod_meshes: Vec::new(),
        },
    );

    let mut sync = sync_morph_targets_to_render.into_system();
    sync.initialize(&mut app.world);
    sync.run(&mut app.world);
    let first = app
        .world
        .resource::<MeshVertexOverrideStore>()
        .get(entity)
        .expect("first morph buffer should be published");
    assert!(app.world.resource::<BufferStore>().get(first).is_ok());

    sync.run(&mut app.world);
    let second = app
        .world
        .resource::<MeshVertexOverrideStore>()
        .get(entity)
        .expect("replacement morph buffer should be published");
    assert_ne!(first, second);
    assert!(app.world.resource::<BufferStore>().get(first).is_err());
    assert!(app.world.resource::<BufferStore>().get(second).is_ok());

    app.world
        .get_component_mut::<MorphWeights>(entity)
        .unwrap()
        .weights
        .clear();
    sync.run(&mut app.world);
    assert!(app
        .world
        .resource::<MeshVertexOverrideStore>()
        .get(entity)
        .is_none());
    assert!(app.world.resource::<BufferStore>().get(second).is_err());
}

#[test]
fn transform_animation_targets_bind_to_their_own_instance_controller() {
    let mut world = World::new();
    world.register_component::<PoseOutput>("PoseOutput");
    world.register_component::<Animator3D>("Animator3D");
    world.register_component::<SkeletonRef>("SkeletonRef");
    world.register_component::<SkinRef>("SkinRef");
    world.register_component::<TransformAnimationTarget3D>("TransformAnimationTarget3D");
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<MorphWeights>("MorphWeights");
    world.register_component::<MorphTargetRef>("MorphTargetRef");
    world.register_component::<SkinningData>("SkinningData");
    world.insert_resource(AnimationControllerOutputCache::default());

    let skeleton = make_test_skeleton(1);

    let controller_a = world.spawn();
    world.add_component(
        controller_a,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), skeleton.clone()),
        },
    );
    world.add_component(
        controller_a,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    world.add_component(
        controller_a,
        PoseOutput {
            local_transforms: vec![BoneTransform {
                translation: Vec3::new(10.0, 0.0, 0.0),
                rotation: Quat::from_rotation_y(0.25),
                scale: Vec3::splat(2.0),
            }],
        },
    );
    world.add_component(
        controller_a,
        MorphWeights {
            weights: vec![("Smile".to_string(), 0.25)],
        },
    );
    world.add_component(
        controller_a,
        SkinningData {
            matrices: vec![Mat4::from_translation(Vec3::X)],
        },
    );

    let controller_b = world.spawn();
    world.add_component(
        controller_b,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), skeleton),
        },
    );
    world.add_component(
        controller_b,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    world.add_component(
        controller_b,
        PoseOutput {
            local_transforms: vec![BoneTransform {
                translation: Vec3::new(20.0, 0.0, 0.0),
                rotation: Quat::from_rotation_y(0.5),
                scale: Vec3::splat(3.0),
            }],
        },
    );
    world.add_component(
        controller_b,
        MorphWeights {
            weights: vec![("Smile".to_string(), 0.75)],
        },
    );
    world.add_component(
        controller_b,
        SkinningData {
            matrices: vec![Mat4::from_translation(Vec3::Y)],
        },
    );

    let controller_unready = world.spawn();
    world.add_component(controller_unready, Parent(controller_a));
    world.add_component(
        controller_unready,
        SkeletonRef {
            skeleton: Handle::new(AssetId::new()),
        },
    );
    world.add_component(
        controller_unready,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    world.add_component(
        controller_unready,
        PoseOutput {
            local_transforms: vec![BoneTransform {
                translation: Vec3::new(30.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            }],
        },
    );

    let controller_disabled = world.spawn();
    world.add_component(controller_disabled, Parent(controller_a));
    world.add_component(
        controller_disabled,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), make_test_skeleton(1)),
        },
    );
    let mut disabled_animator = Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default());
    disabled_animator.enabled = false;
    world.add_component(controller_disabled, disabled_animator);
    world.add_component(
        controller_disabled,
        PoseOutput {
            local_transforms: vec![BoneTransform {
                translation: Vec3::new(40.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            }],
        },
    );

    let target_a = world.spawn();
    world.add_component(target_a, Parent(controller_a));
    world.add_component(
        target_a,
        TransformAnimationTarget3D {
            bone_index: 0,
            import_scale: 1.5,
        },
    );
    world.add_component(target_a, LocalTransform3D::identity());
    world.add_component(target_a, MorphWeights::default());
    world.add_component(
        target_a,
        MorphTargetRef {
            morphs: Handle::new(AssetId::NIL),
        },
    );
    world.add_component(
        target_a,
        SkinningData {
            matrices: Vec::new(),
        },
    );
    world.add_component(
        target_a,
        SkinRef {
            skin: Handle::new(AssetId::NIL),
        },
    );

    let target_b = world.spawn();
    world.add_component(target_b, Parent(controller_b));
    world.add_component(
        target_b,
        TransformAnimationTarget3D {
            bone_index: 0,
            import_scale: 1.0,
        },
    );

    let target_unready = world.spawn();
    world.add_component(target_unready, Parent(controller_unready));
    world.add_component(
        target_unready,
        TransformAnimationTarget3D {
            bone_index: 0,
            import_scale: 1.0,
        },
    );

    let target_disabled = world.spawn();
    world.add_component(target_disabled, Parent(controller_disabled));
    world.add_component(
        target_disabled,
        TransformAnimationTarget3D {
            bone_index: 0,
            import_scale: 1.0,
        },
    );
    world.add_component(
        target_disabled,
        LocalTransform3D {
            position: Vec3::new(6.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(
        target_disabled,
        MorphWeights {
            weights: vec![("Frozen".to_string(), 0.6)],
        },
    );
    world.add_component(
        target_disabled,
        MorphTargetRef {
            morphs: Handle::new(AssetId::NIL),
        },
    );
    world.add_component(
        target_disabled,
        SkinningData {
            matrices: vec![Mat4::from_translation(Vec3::NEG_Z)],
        },
    );
    world.add_component(
        target_disabled,
        SkinRef {
            skin: Handle::new(AssetId::NIL),
        },
    );
    world.add_component(
        target_unready,
        LocalTransform3D {
            position: Vec3::new(5.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(
        target_unready,
        MorphWeights {
            weights: vec![("Stale".to_string(), 1.0)],
        },
    );
    world.add_component(
        target_unready,
        MorphTargetRef {
            morphs: Handle::new(AssetId::NIL),
        },
    );
    world.add_component(
        target_unready,
        SkinningData {
            matrices: vec![Mat4::IDENTITY],
        },
    );
    world.add_component(
        target_unready,
        SkinRef {
            skin: Handle::new(AssetId::NIL),
        },
    );
    world.add_component(target_b, LocalTransform3D::identity());
    world.add_component(target_b, MorphWeights::default());
    world.add_component(
        target_b,
        MorphTargetRef {
            morphs: Handle::new(AssetId::NIL),
        },
    );
    world.add_component(
        target_b,
        SkinningData {
            matrices: Vec::new(),
        },
    );
    world.add_component(
        target_b,
        SkinRef {
            skin: Handle::new(AssetId::NIL),
        },
    );

    let target_manual = world.spawn();
    world.add_component(
        target_manual,
        MorphWeights {
            weights: vec![("Manual".to_string(), 0.4)],
        },
    );
    world.add_component(
        target_manual,
        MorphTargetRef {
            morphs: Handle::new(AssetId::NIL),
        },
    );
    world.add_component(
        target_manual,
        SkinningData {
            matrices: vec![Mat4::from_translation(Vec3::Z)],
        },
    );
    world.add_component(
        target_manual,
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

    assert_eq!(
        world
            .get_component::<LocalTransform3D>(target_a)
            .unwrap()
            .position,
        Vec3::new(15.0, 0.0, 0.0)
    );
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(target_a)
            .unwrap()
            .scale,
        Vec3::splat(3.0)
    );
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(target_b)
            .unwrap()
            .position,
        Vec3::new(20.0, 0.0, 0.0)
    );
    assert_eq!(
        world
            .get_component::<MorphWeights>(target_a)
            .unwrap()
            .get_weight("Smile"),
        0.25
    );
    assert_eq!(
        world
            .get_component::<MorphWeights>(target_b)
            .unwrap()
            .get_weight("Smile"),
        0.75
    );
    let target_a_model =
        local_transform_to_mat4(*world.get_component::<LocalTransform3D>(target_a).unwrap());
    let target_a_skin = world
        .get_component::<SkinningData>(target_a)
        .unwrap()
        .matrices[0];
    assert_mat4_approx_eq(
        target_a_model * target_a_skin,
        Mat4::from_scale(Vec3::splat(1.5)) * Mat4::from_translation(Vec3::X),
    );
    let target_b_model =
        local_transform_to_mat4(*world.get_component::<LocalTransform3D>(target_b).unwrap());
    let target_b_skin = world
        .get_component::<SkinningData>(target_b)
        .unwrap()
        .matrices[0];
    assert_mat4_approx_eq(
        target_b_model * target_b_skin,
        Mat4::from_translation(Vec3::Y),
    );
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(target_unready)
            .unwrap()
            .position,
        Vec3::new(5.0, 0.0, 0.0)
    );
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(target_disabled)
            .unwrap()
            .position,
        Vec3::new(6.0, 0.0, 0.0)
    );
    assert!(world
        .get_component::<MorphWeights>(target_unready)
        .unwrap()
        .weights
        .is_empty());
    assert!(world
        .get_component::<SkinningData>(target_unready)
        .unwrap()
        .matrices
        .is_empty());
    assert_eq!(
        world
            .get_component::<MorphWeights>(target_disabled)
            .unwrap()
            .weights,
        vec![("Frozen".to_string(), 0.6)]
    );
    assert_eq!(
        world
            .get_component::<SkinningData>(target_disabled)
            .unwrap()
            .matrices,
        vec![Mat4::from_translation(Vec3::NEG_Z)]
    );
    assert_eq!(
        world
            .get_component::<MorphWeights>(target_manual)
            .unwrap()
            .weights,
        vec![("Manual".to_string(), 0.4)]
    );
    assert_eq!(
        world
            .get_component::<SkinningData>(target_manual)
            .unwrap()
            .matrices,
        vec![Mat4::from_translation(Vec3::Z)]
    );
}

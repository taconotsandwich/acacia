/// Build a loaded `Skin3D` handle so `sync_skinned_mesh_renderers` sees an asset.
fn loaded_skin(skeleton_id: AssetId, bind_correction: Vec<Mat4>) -> Handle<Skin3D> {
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, Skin3D {
        skeleton_id,
        influences: acacia_core::SkinInfluences::new(vec![1], vec![acacia_core::SkinInfluence::default()]).unwrap(),
        bind_correction,
    }));
    handle
}

fn sync_one_skin(skin: Handle<Skin3D>, matrices: Vec<Mat4>) -> Vec<Mat4> {
    let mut world = World::new();
    world.register_component::<SkinRef>("SkinRef");
    world.register_component::<SkinningData>("SkinningData");
    world.register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer");
    world.insert_resource(AssetServer::new());

    let entity = world.spawn();
    world.add_component(entity, SkinRef { skin });
    world.add_component(entity, SkinningData { matrices });
    world.add_component(entity, SkinnedMeshRenderer::default());

    let mut sync = sync_skinned_mesh_renderers.into_system();
    sync.initialize(&mut world);
    sync.run(&mut world);

    let renderer = world
        .get_component::<SkinnedMeshRenderer>(entity)
        .unwrap();
    let matrices = renderer.skin_matrices().to_vec();
    drop(renderer);
    matrices.to_glam()
}

#[test]
fn empty_bind_correction_leaves_skinning_matrices_untouched() {
    let matrices = vec![
        Mat4::from_scale(Vec3::splat(2.0)),
        Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0)),
    ];
    let skin = loaded_skin(AssetId::new(), Vec::new());

    let synced = sync_one_skin(skin, matrices.clone());

    assert_eq!(
        synced, matrices,
        "a mesh binding like the skeleton must pass the shared palette through unchanged"
    );
}

#[test]
fn mismatched_bind_correction_length_falls_back_to_shared_palette() {
    let matrices = vec![Mat4::IDENTITY, Mat4::from_scale(Vec3::splat(3.0))];
    // An asset baked against a different bone count must not corrupt output.
    let skin = loaded_skin(AssetId::new(), vec![Mat4::from_scale(Vec3::splat(9.0))]);

    let synced = sync_one_skin(skin, matrices.clone());

    assert_eq!(synced, matrices);
}

#[test]
fn unchanged_render_skinning_reuses_component_allocations() {
    let mut world = World::new();
    world.register_component::<SkinRef>("SkinRef");
    world.register_component::<SkinningData>("SkinningData");
    world.register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer");
    world.insert_resource(AssetServer::new());

    let entity = world.spawn();
    world.add_component(
        entity,
        SkinRef {
            skin: loaded_skin(AssetId::new(), vec![Mat4::IDENTITY]),
        },
    );
    world.add_component(
        entity,
        SkinningData {
            matrices: vec![Mat4::IDENTITY],
        },
    );
    world.add_component(entity, SkinnedMeshRenderer::default());

    let mut sync = sync_skinned_mesh_renderers.into_system();
    sync.initialize(&mut world);
    sync.run(&mut world);
    let first = {
        let renderer = world
            .get_component::<SkinnedMeshRenderer>(entity)
            .unwrap();
        (
            renderer.skin_matrices().as_ptr(),
            renderer.skin_influences().vertex(0).unwrap().as_ptr(),
        )
    };

    sync.run(&mut world);
    let second = {
        let renderer = world
            .get_component::<SkinnedMeshRenderer>(entity)
            .unwrap();
        (
            renderer.skin_matrices().as_ptr(),
            renderer.skin_influences().vertex(0).unwrap().as_ptr(),
        )
    };

    assert_eq!(first, second);
}

#[test]
fn per_mesh_bind_correction_recovers_each_mesh_bind_pose() {
    // Two meshes skinned by one bone, bound at different scales: this is the
    // Lapwing case, where clothing binds at ~1.1177 and the body at 1.0 while
    // the skeleton can only carry one inverse-bind matrix.
    let body_bind = Mat4::from_scale(Vec3::splat(1.0)).inverse();
    let cloth_bind = Mat4::from_scale(Vec3::splat(1.117_754_7)).inverse();
    let model_space = Mat4::from_translation(Vec3::new(0.0, 1.5, 0.0))
        * Mat4::from_rotation_y(0.35)
        * Mat4::from_scale(Vec3::splat(1.2));

    // The skeleton keeps the first bind matrix it saw; the shared palette is
    // therefore `model_space * body_bind` for both meshes.
    let shared = vec![model_space * body_bind];
    let skeleton_id = AssetId::new();

    let body = sync_one_skin(loaded_skin(skeleton_id, Vec::new()), shared.clone());
    let cloth_correction = body_bind.inverse() * cloth_bind;
    let cloth = sync_one_skin(
        loaded_skin(skeleton_id, vec![cloth_correction]),
        shared.clone(),
    );

    assert_ne!(
        body[0], cloth[0],
        "meshes bound at different poses must not receive the same skinning matrix"
    );

    // Each mesh must end up at `model_space * its own inverse bind`.
    let expect_body = model_space * body_bind;
    let expect_cloth = model_space * cloth_bind;
    assert_mat4_eq(body[0], expect_body);
    assert_mat4_eq(cloth[0], expect_cloth);
}

#[test]
fn mesh_local_palette_and_draw_transform_recover_the_controller_pose_once() {
    // `apply_transform_animation_targets` rebases a controller-space palette
    // into the mesh node's local space before render sync. Lapwing's clothing
    // nodes carry this exact non-unit scale, so cancelling it again in render
    // sync shrinks and displaces those parts relative to the body.
    let node = Mat4::from_scale(Vec3::splat(1.117_754_7));
    let controller_pose =
        Mat4::from_translation(Vec3::new(0.0, 1.3, 0.0)) * Mat4::from_rotation_y(0.4);
    let mesh_local_palette = node.inverse() * controller_pose;
    let correction = Mat4::from_scale(Vec3::splat(0.9));
    let skin = loaded_skin(AssetId::new(), vec![correction]);

    let synced = sync_one_skin(skin, vec![mesh_local_palette]);

    assert_mat4_eq(node * synced[0], controller_pose * correction);
}

fn assert_mat4_eq(actual: Mat4, expected: Mat4) {
    for (a, e) in actual
        .to_cols_array()
        .iter()
        .zip(expected.to_cols_array().iter())
    {
        assert!(
            (a - e).abs() < 1e-5,
            "matrix mismatch: {actual:?} != {expected:?}"
        );
    }
}

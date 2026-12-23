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
    world.register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer");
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
    let mut renderer = SkinnedMeshRenderer::default();
    renderer.set_skinning(
        vec![Mat4::IDENTITY],
        acacia_core::SkinInfluences::new(vec![1], vec![acacia_core::SkinInfluence::default()]).unwrap(),
    );
    world.add_component(entity, renderer);

    let mut sync = sync_skinned_mesh_renderers.into_system();
    sync.initialize(&mut world);
    sync.run(&mut world);

    let renderer = world

        .get_component::<SkinnedMeshRenderer>(entity)

        .unwrap();
    assert!(renderer.skin_matrices().is_empty());
    assert_eq!(renderer.influences().vertex_count(), 0);
}

#[test]
fn missing_morph_asset_clears_stale_skinned_morph_output() {
    let mut world = World::new();
    world.register_component::<MorphTargetRef>("MorphTargetRef");
    world.register_component::<MorphWeights>("MorphWeights");
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer");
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
    world.add_component(entity, MeshFilter::new(Handle::new(AssetId::NIL)));
    let mut renderer = SkinnedMeshRenderer::default();
    acacia_render3d::engine::skinned_mesh_set_morphs(
        &mut renderer,
        Arc::new(MorphTargetSet::new(Arc::new(smile_and_blink_morph_data()))),
        vec![MorphWeight { target: 0, weight: 1.0 }],
    );
    world.add_component(entity, renderer);

    let mut sync = sync_morph_targets_to_render.into_system();
    sync.initialize(&mut world);
    sync.run(&mut world);

    let renderer = world

        .get_component::<SkinnedMeshRenderer>(entity)

        .unwrap();
    assert!(acacia_render3d::engine::skinned_mesh_morph_targets(&renderer).is_none());
    assert!(acacia_render3d::engine::skinned_mesh_morph_weights(&renderer).is_empty());
}

#[test]
fn unchanged_skinned_morph_inputs_reuse_sync_snapshot() {
    let mut world = World::new();
    world.register_component::<MorphTargetRef>("MorphTargetRef");
    world.register_component::<MorphWeights>("MorphWeights");
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer");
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
    world.add_component(entity, MeshFilter::new(Handle::new(AssetId::NIL)));
    world.add_component(entity, SkinnedMeshRenderer::default());

    let mut sync = sync_morph_targets_to_render.into_system();
    sync.initialize(&mut world);
    sync.run(&mut world);
    let first = {
        let cache = world.resource::<SkinnedMorphSyncCache>();
        let state = cache.entries.get(&entity).unwrap();
        let renderer = world
            .get_component::<SkinnedMeshRenderer>(entity)
            .unwrap();
        (
            state.weights.as_ptr(),
            Arc::as_ptr(acacia_render3d::engine::skinned_mesh_morph_targets(&renderer).unwrap()),
            acacia_render3d::engine::skinned_mesh_morph_weights(&renderer).as_ptr(),
            acacia_render3d::engine::skinned_mesh_morph_revision(&renderer),
        )
    };

    sync.run(&mut world);
    let second = {
        let cache = world.resource::<SkinnedMorphSyncCache>();
        let state = cache.entries.get(&entity).unwrap();
        let renderer = world
            .get_component::<SkinnedMeshRenderer>(entity)
            .unwrap();
        (
            state.weights.as_ptr(),
            Arc::as_ptr(acacia_render3d::engine::skinned_mesh_morph_targets(&renderer).unwrap()),
            acacia_render3d::engine::skinned_mesh_morph_weights(&renderer).as_ptr(),
            acacia_render3d::engine::skinned_mesh_morph_revision(&renderer),
        )
    };

    assert_eq!(first, second);
}

fn morph_sync_world() -> World {
    let mut world = World::new();
    world.register_component::<MorphTargetRef>("MorphTargetRef");
    world.register_component::<MorphWeights>("MorphWeights");
    world.register_component::<ScriptedMorphWeights>("ScriptedMorphWeights");
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer");
    world.insert_resource(AssetServer::new());
    world.insert_resource(SkinnedMorphSyncCache::default());
    world
}

/// Two targets whose deltas fall on different axes, so one delta triple reads
/// back as the weight each target contributed.
fn smile_and_blink_morph_data() -> MorphTargetData {
    MorphTargetData {
        vertex_count: 1,
        targets: vec![
            MorphTarget {
                name: "Smile".to_string(),
                default_weight: 0.0,
                position_deltas: vec![[1.0, 0.0, 0.0]],
                normal_deltas: vec![[0.0, 1.0, 0.0]],
            },
            MorphTarget {
                name: "Blink".to_string(),
                default_weight: 0.0,
                position_deltas: vec![[0.0, 0.0, 1.0]],
                normal_deltas: vec![[0.0, 0.0, 0.0]],
            },
        ],
    }
}

fn spawn_skinned_morph_entity(world: &mut World, animated: Vec<(String, f32)>) -> Entity {
    let entity = world.spawn();
    world.add_component(
        entity,
        MorphTargetRef {
            morphs: loaded_handle(AssetId::new(), smile_and_blink_morph_data()),
        },
    );
    world.add_component(entity, MorphWeights { weights: animated });
    world.add_component(entity, MeshFilter::new(Handle::new(AssetId::NIL)));
    world.add_component(entity, SkinnedMeshRenderer::default());
    entity
}

/// The position and normal deltas the renderer's active targets sum to per
/// vertex, accumulated in target order as the deformation kernel does.
fn weighted_morph_deltas(world: &World, entity: Entity) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let renderer = world
        .get_component::<SkinnedMeshRenderer>(entity)
        .unwrap();
    let targets = acacia_render3d::engine::skinned_mesh_morph_targets(&renderer).expect("morph targets synced");
    let vertex_count = targets.vertex_count() as usize;
    let mut positions = vec![[0.0; 3]; vertex_count];
    let mut normals = vec![[0.0; 3]; vertex_count];
    for weight in acacia_render3d::engine::skinned_mesh_morph_weights(&renderer) {
        let deltas = targets.target(weight.target as usize);
        add_weighted_deltas(&mut positions, deltas.positions, weight.weight);
        add_weighted_deltas(&mut normals, deltas.normals, weight.weight);
    }
    (positions, normals)
}

fn add_weighted_deltas(sums: &mut [[f32; 3]], deltas: &[[f32; 3]], weight: f32) {
    for (sum, delta) in sums.iter_mut().zip(deltas) {
        for (sum, delta) in sum.iter_mut().zip(delta) {
            *sum += weight * delta;
        }
    }
}

fn morph_position_delta(world: &World, entity: Entity) -> [f32; 3] {
    weighted_morph_deltas(world, entity).0[0]
}

#[test]
fn scripted_morph_weights_outlive_cleared_animated_weights() {
    let mut world = morph_sync_world();
    let entity = spawn_skinned_morph_entity(&mut world, vec![("Smile".to_string(), 1.0)]);
    world.add_component(
        entity,
        ScriptedMorphWeights {
            weights: vec![("Blink".to_string(), 0.25)],
        },
    );

    let mut sync = sync_morph_targets_to_render.into_system();
    sync.initialize(&mut world);
    sync.run(&mut world);
    assert_eq!(morph_position_delta(&world, entity), [1.0, 0.0, 0.25]);

    // Animation rewrites MorphWeights whole every frame, so the scripted layer
    // is the only place a script's pose can survive that.
    world
        .get_component_mut::<MorphWeights>(entity)
        .unwrap()
        .weights
        .clear();
    sync.run(&mut world);
    assert_eq!(morph_position_delta(&world, entity), [0.0, 0.0, 0.25]);
}

#[test]
fn scripted_morph_weight_overrides_the_animated_weight_for_a_target() {
    let mut world = morph_sync_world();
    let entity = spawn_skinned_morph_entity(&mut world, vec![("Smile".to_string(), 1.0)]);
    world.add_component(
        entity,
        ScriptedMorphWeights {
            weights: vec![("Smile".to_string(), 0.25)],
        },
    );

    let mut sync = sync_morph_targets_to_render.into_system();
    sync.initialize(&mut world);
    sync.run(&mut world);

    // The scripted value replaces the animated one rather than adding to it.
    assert_eq!(morph_position_delta(&world, entity), [0.25, 0.0, 0.0]);
}

#[test]
fn animated_morph_weights_render_unchanged_without_a_scripted_layer() {
    let mut world = morph_sync_world();
    let entity = spawn_skinned_morph_entity(&mut world, vec![("Smile".to_string(), 0.5)]);

    let mut sync = sync_morph_targets_to_render.into_system();
    sync.initialize(&mut world);
    sync.run(&mut world);

    let (positions, normals) = weighted_morph_deltas(&world, entity);
    assert_eq!(positions, [[0.5, 0.0, 0.0]]);
    assert_eq!(normals, [[0.0, 0.5, 0.0]]);
}

#[test]
fn scripted_morph_weights_for_unknown_targets_are_ignored() {
    let mut world = morph_sync_world();
    let entity = spawn_skinned_morph_entity(&mut world, Vec::new());
    world.add_component(
        entity,
        ScriptedMorphWeights {
            weights: vec![("Grin".to_string(), 1.0), ("Smile".to_string(), 0.5)],
        },
    );

    let mut sync = sync_morph_targets_to_render.into_system();
    sync.initialize(&mut world);
    sync.run(&mut world);

    assert_eq!(morph_position_delta(&world, entity), [0.5, 0.0, 0.0]);
}

#[test]
fn a_scripted_weight_change_alone_republishes_morph_output() {
    let mut world = morph_sync_world();
    let entity = spawn_skinned_morph_entity(&mut world, vec![("Smile".to_string(), 1.0)]);
    world.add_component(entity, ScriptedMorphWeights::default());

    let mut sync = sync_morph_targets_to_render.into_system();
    sync.initialize(&mut world);
    sync.run(&mut world);
    let published = acacia_render3d::engine::skinned_mesh_morph_revision(
        &world
            .get_component::<SkinnedMeshRenderer>(entity)
            .unwrap(),
    );

    sync.run(&mut world);
    assert_eq!(
        acacia_render3d::engine::skinned_mesh_morph_revision(
            &world
                .get_component::<SkinnedMeshRenderer>(entity)
                .unwrap(),
        ),
        published,
        "an idle frame should reuse the cached morph output"
    );

    world
        .get_component_mut::<ScriptedMorphWeights>(entity)
        .unwrap()
        .set_weight("Smile", 0.25);
    sync.run(&mut world);

    let renderer = world

        .get_component::<SkinnedMeshRenderer>(entity)

        .unwrap();
    assert!(acacia_render3d::engine::skinned_mesh_morph_revision(&renderer) > published);
    assert_eq!(weighted_morph_deltas(&world, entity).0, [[0.25, 0.0, 0.0]]);
}

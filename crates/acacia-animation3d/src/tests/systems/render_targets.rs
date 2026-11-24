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

    let renderer = world
        .get_component::<SkinnedMeshRenderer3D>(entity)
        .unwrap();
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

    let renderer = world
        .get_component::<SkinnedMeshRenderer3D>(entity)
        .unwrap();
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
        let renderer = world
            .get_component::<SkinnedMeshRenderer3D>(entity)
            .unwrap();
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
        let renderer = world
            .get_component::<SkinnedMeshRenderer3D>(entity)
            .unwrap();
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
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu);
    eprintln!(
        "{}",
        acacia_gpu::test_helpers::GpuFacts::from_device(
            &app.world.resource::<acacia_gpu::GpuDevice>()
        )
        .evidence_line()
    );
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

fn morph_sync_world() -> World {
    let mut world = World::new();
    world.register_component::<MorphTargetRef>("MorphTargetRef");
    world.register_component::<MorphWeights>("MorphWeights");
    world.register_component::<ScriptedMorphWeights>("ScriptedMorphWeights");
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    world.register_component::<SkinnedMeshRenderer3D>("SkinnedMeshRenderer3D");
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
    world.add_component(
        entity,
        MeshFilter3D {
            mesh: Handle::new(AssetId::NIL),
            lod_meshes: Vec::new(),
        },
    );
    world.add_component(entity, SkinnedMeshRenderer3D::default());
    entity
}

fn morph_position_delta(world: &World, entity: Entity) -> [f32; 3] {
    let renderer = world
        .get_component::<SkinnedMeshRenderer3D>(entity)
        .unwrap();
    renderer.morph_position_deltas()[0]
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

    let renderer = world
        .get_component::<SkinnedMeshRenderer3D>(entity)
        .unwrap();
    assert_eq!(renderer.morph_position_deltas(), [[0.5, 0.0, 0.0]]);
    assert_eq!(renderer.morph_normal_deltas(), [[0.0, 0.5, 0.0]]);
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
    let published = world
        .get_component::<SkinnedMeshRenderer3D>(entity)
        .unwrap()
        .morph_revision();

    sync.run(&mut world);
    assert_eq!(
        world
            .get_component::<SkinnedMeshRenderer3D>(entity)
            .unwrap()
            .morph_revision(),
        published,
        "an idle frame should reuse the cached morph output"
    );

    world
        .get_component_mut::<ScriptedMorphWeights>(entity)
        .unwrap()
        .set_weight("Smile", 0.25);
    sync.run(&mut world);

    let renderer = world
        .get_component::<SkinnedMeshRenderer3D>(entity)
        .unwrap();
    assert!(renderer.morph_revision() > published);
    assert_eq!(renderer.morph_position_deltas(), [[0.25, 0.0, 0.0]]);
}

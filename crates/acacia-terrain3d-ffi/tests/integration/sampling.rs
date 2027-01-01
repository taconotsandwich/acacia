#[test]
fn sample_height_returns_error_for_dead_entity() {
    let mut world = World::new();
    register_components(&mut world);
    // Use an obviously-invalid entity (raw bits = 0).
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(Entity::new(99_999, 1));
        assert_eq!(sample_height_value(entity, 0.0, 0.0), Err(StatusCode::EntityDead),);
    });
}

#[test]
fn sample_height_returns_error_without_terrain_component() {
    let mut world = World::new();
    register_components(&mut world);
    let bare_entity = world.spawn();
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(bare_entity);
        assert_eq!(
            sample_height_value(entity, 0.0, 0.0),
            Err(StatusCode::ComponentNotFound),
        );
    });
}

#[test]
fn sample_height_returns_midpoint_for_flat_loaded_tile() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        let result = sample_height_value(entity, 2.0, 2.0).unwrap();
        // The flat-tile fixture has every texel at value 32_768 /
        // 65_535 ~= 0.5. With height_range (0, 100) the world
        // height is ~50. Allow a few centimetres of bilinear
        // floating-point slop.
        assert!((result - 50.0).abs() < 0.1, "expected ~50, got {result}");
    });
}

#[test]
fn sample_height_out_of_bounds_returns_error() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        // X past the grid's 4-metre extent.
        assert_eq!(
            sample_height_value(entity, 999.0, 0.0),
            Err(StatusCode::InvalidArgument),
        );
    });
}

#[test]
fn try_sample_height_returns_status_without_sentinel() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        let mut height = Slot::new(-1.0_f32);

        let status = acacia_terrain3d_try_sample_height(entity, 2.0, 2.0, height.out());
        assert_eq!(status, StatusCode::Ok);
        let sampled = height.get();
        assert!(
            (sampled - 50.0).abs() < 0.1,
            "expected explicit height ~50, got {sampled}",
        );

        let status = acacia_terrain3d_try_sample_height(entity, 999.0, 0.0, height.out());
        assert_eq!(status, StatusCode::InvalidArgument);
        let kept = height.get();
        assert!(
            (kept - 50.0).abs() < 0.1,
            "failed probe must not overwrite the previous explicit height: {kept}",
        );
    });
}

#[test]
fn try_sample_height_rejects_invalid_native_shape() {
    let mut world = World::new();
    register_components(&mut world);
    let bare_entity = world.spawn();
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(bare_entity);
        let mut height = Slot::new(0.0_f32);

        let status = acacia_terrain3d_try_sample_height(entity, 0.0, 0.0, height.out());
        assert_eq!(status, StatusCode::ComponentNotFound);

        let status = acacia_terrain3d_try_sample_height(entity, f32::NAN, 0.0, height.out());
        assert_eq!(status, StatusCode::InvalidArgument);

        let status = acacia_terrain3d_try_sample_height(entity, 0.0, 0.0, Out::null());
        assert_eq!(status, StatusCode::InvalidArgument);
    });
}

#[test]
fn get_height_range_writes_min_and_max() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        let mut min = Slot::new(-1.0_f32);
        let mut max = Slot::new(-1.0_f32);
        let status = acacia_terrain3d_get_height_range(entity, min.out(), max.out());
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(min.get(), 0.0);
        assert_eq!(max.get(), 100.0);
    });
}

#[test]
fn get_grid_size_returns_one_by_one_for_fixture() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        let mut w = Slot::new(0_u32);
        let mut h = Slot::new(0_u32);
        let status = acacia_terrain3d_get_grid_size(entity, w.out(), h.out());
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(w.get(), 1);
        assert_eq!(h.get(), 1);
    });
}

#[test]
fn get_resolutions_writes_heightmap_and_splatmap_resolution() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    let data = Handle::<TerrainData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&data);
    acacia_loader::engine::handle_set_loaded(
        &data,
        acacia_terrain::engine::terrain3d::new_terrain_data(acacia_terrain::engine::terrain3d::TerrainDataFields {
            splatmap_resolution: 8,
            ..acacia_terrain::engine::terrain3d::TerrainDataFields {
                grid_size: UVec2::new(1, 1),
                tile_world_size: 4.0,
                height_range: (0.0, 100.0),
                heightmap_resolution: 4,
                heightmap_format: HeightmapFormat::R16Unorm,
                splatmap_resolution: 4,
                layers: Vec::new(),
                collision_resolution: 0,
                friction: 1.0,
                restitution: 0.0,
                collision_filter: acacia_ecs::CollisionFilter {
                    membership: u32::MAX,
                    mask: u32::MAX,
                },
                tiles: std::collections::BTreeMap::new(),
            }
        }),
    );
    world
        .get_component_mut::<Terrain3D>(terrain_entity)
        .expect("fixture terrain")
        .set_terrain_data(data);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        let mut heightmap = Slot::new(0_u32);
        let mut splatmap = Slot::new(0_u32);
        let status = acacia_terrain3d_get_resolutions(entity, heightmap.out(), splatmap.out());
        assert_eq!(status, StatusCode::Ok);
        assert_eq!((heightmap.get(), splatmap.get()), (4, 8));
    });
}

#[test]
fn get_resolutions_rejects_unloaded_terrain_data() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    world
        .get_component_mut::<Terrain3D>(terrain_entity)
        .expect("fixture terrain")
        .set_terrain_data(Handle::new(AssetId::new()));
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        let mut heightmap = Slot::new(0_u32);
        let mut splatmap = Slot::new(0_u32);
        let status = acacia_terrain3d_get_resolutions(entity, heightmap.out(), splatmap.out());
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!((heightmap.get(), splatmap.get()), (0, 0));
    });
}

#[test]
fn get_physics_writes_the_terrain_data_collider_material() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    let data = Handle::<TerrainData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&data);
    acacia_loader::engine::handle_set_loaded(
        &data,
        acacia_terrain::engine::terrain3d::new_terrain_data(acacia_terrain::engine::terrain3d::TerrainDataFields {
            friction: 0.25,
            restitution: 0.5,
            collision_filter: acacia_ecs::CollisionFilter {
                membership: 0b0101,
                mask: 0b0011_0000,
            },
            ..acacia_terrain::engine::terrain3d::TerrainDataFields {
                grid_size: UVec2::new(1, 1),
                tile_world_size: 4.0,
                height_range: (0.0, 100.0),
                heightmap_resolution: 4,
                heightmap_format: HeightmapFormat::R16Unorm,
                splatmap_resolution: 4,
                layers: Vec::new(),
                collision_resolution: 0,
                friction: 1.0,
                restitution: 0.0,
                collision_filter: acacia_ecs::CollisionFilter {
                    membership: u32::MAX,
                    mask: u32::MAX,
                },
                tiles: std::collections::BTreeMap::new(),
            }
        }),
    );
    world
        .get_component_mut::<Terrain3D>(terrain_entity)
        .expect("fixture terrain")
        .set_terrain_data(data);
    with_scoped_world(&mut world, || {
        let mut physics = Slot::new(FfiTerrainPhysics {
            friction: f32::NAN,
            restitution: f32::NAN,
            collision_membership: 0,
            collision_mask: 0,
        });
        let status = acacia_terrain3d_get_physics(FfiEntity::from(terrain_entity), physics.out());
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            physics.get(),
            FfiTerrainPhysics {
                friction: 0.25,
                restitution: 0.5,
                collision_membership: 0b0101,
                collision_mask: 0b0011_0000,
            }
        );
    });
}

#[test]
fn get_physics_reports_unloaded_data_missing_terrain_and_null_out() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    world
        .get_component_mut::<Terrain3D>(terrain_entity)
        .expect("fixture terrain")
        .set_terrain_data(Handle::new(AssetId::new()));
    let bare = world.spawn();
    with_scoped_world(&mut world, || {
        let mut physics = Slot::new(FfiTerrainPhysics {
            friction: 0.0,
            restitution: 0.0,
            collision_membership: 0,
            collision_mask: 0,
        });
        let terrain = FfiEntity::from(terrain_entity);
        assert_eq!(
            acacia_terrain3d_get_physics(terrain, physics.out()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_terrain3d_get_physics(FfiEntity::from(bare), physics.out()),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            acacia_terrain3d_get_physics(terrain, Out::null()),
            StatusCode::InvalidArgument
        );
    });
}

#[test]
fn get_layer_count_zero_for_fixture() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        let count = acacia_terrain3d_get_layer_count(entity);
        assert_eq!(count, 0);
    });
}

#[test]
fn sample_height_respects_terrain_world_origin() {
    // Place the terrain at world (100, 50). The flat tile then
    // covers world XZ [100, 104] x [50, 54]. Sampling at world
    // (102, 52) — the terrain-local centre — should still
    // return ~50.0 (the midpoint value). Sampling at (2, 2)
    // (the OLD interpretation) should now return the sentinel.
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = world.spawn();
    let data_handle = Handle::<TerrainData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&data_handle);
    acacia_loader::engine::handle_set_loaded(&data_handle, flat_terrain_data());
    world.add_component(
        terrain_entity,
        Terrain3D::default()
            .with_terrain_data(data_handle)
            .with_world_origin_xz(Vector2::new(100.0, 50.0))
            .unwrap()
            .with_streaming_config(
                StreamingConfig::default()
                    .with_load_distance(1_000.0)
                    .with_hysteresis_margin(100.0)
                    .with_memory_budget_mb(0)
                    .with_max_concurrent_loads(u32::MAX)
                    .with_mip_streaming(true),
            )
            .unwrap()
            .with_clipmap_levels(6)
            .unwrap()
            .with_clipmap_base_resolution(64)
            .unwrap()
            .with_collision_resolution(0)
            .unwrap(),
    );
    spawn_active_tile(&mut world, terrain_entity);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        // In-bounds at world (102, 52) -> terrain-local (2, 2) ->
        // midpoint of the flat tile.
        let in_bounds = sample_height_value(entity, 102.0, 52.0).unwrap();
        assert!((in_bounds - 50.0).abs() < 0.1, "expected ~50, got {in_bounds}",);
        // Out-of-bounds at world (2, 2) -> terrain-local (-98, -48) ->
        // invalid because the sampler rejects negative local coords.
        assert_eq!(sample_height_value(entity, 2.0, 2.0), Err(StatusCode::InvalidArgument),);
    });
}

#[test]
fn is_hole_returns_zero_for_solid_loaded_tile() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        let r = acacia_terrain3d_is_hole(entity, 2.0, 2.0);
        assert_eq!(r, 0, "flat tile should report solid");
    });
}

#[test]
fn is_hole_tells_ground_it_cannot_answer_for_from_an_error() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        let r = acacia_terrain3d_is_hole(entity, 999.0, 0.0);
        assert_eq!(r, 2, "a position off the terrain has no answer");
        assert_eq!(
            acacia_terrain3d_is_hole(FfiEntity::from(Entity::PLACEHOLDER), 2.0, 2.0),
            -1
        );
    });
}

#[test]
fn sample_normal_returns_up_for_flat_tile() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        let mut nx = Slot::new(0.0_f32);
        let mut ny = Slot::new(0.0_f32);
        let mut nz = Slot::new(0.0_f32);
        let status = acacia_terrain3d_sample_normal(entity, 2.0, 2.0, nx.out(), ny.out(), nz.out());
        assert_eq!(status, StatusCode::Ok);
        assert!(nx.get().abs() < 1e-3 && nz.get().abs() < 1e-3);
        assert!((ny.get() - 1.0).abs() < 1e-3, "flat tile normal should be Y up");
    });
}

#[test]
fn sample_normal_returns_error_without_fallback_for_invalid_probe() {
    let mut world = World::new();
    register_components(&mut world);
    let bare = world.spawn();
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(bare);
        let mut nx = Slot::new(99.0_f32);
        let mut ny = Slot::new(99.0_f32);
        let mut nz = Slot::new(99.0_f32);
        let status = acacia_terrain3d_sample_normal(entity, 0.0, 0.0, nx.out(), ny.out(), nz.out());
        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!((nx.get(), ny.get(), nz.get()), (99.0, 99.0, 99.0));
    });
}

#[test]
fn sample_splat_returns_zero_count_for_layerless_terrain() {
    // The fixture has zero layers, so a probe (max_weights == 0)
    // should report 0 layers — NOT the worst-case 16 — so C# can
    // size its output buffer to the actual layer count.
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        // SAFETY: a null buffer with a zero length only probes the layer count.
        let n = unsafe { acacia_terrain3d_sample_splat(entity, 2.0, 2.0, std::ptr::null_mut(), 0) };
        assert_eq!(n, 0);
    });
}

#[test]
fn sample_splat_returns_error_for_invalid_probe() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        let mut buf = [0.5_f32; 16];
        // SAFETY: `buf` holds the 16 writable floats the call names.
        let n = unsafe { acacia_terrain3d_sample_splat(entity, 999.0, 0.0, buf.as_mut_ptr(), 16) };
        assert_eq!(n, -1);
        for w in buf {
            assert_eq!(w, 0.5);
        }
    });
}

#[test]
fn sample_splat_writes_nothing_for_layerless_terrain() {
    // Fixture has no layers; the buffer should not be touched
    // and the return value should be 0 (matching the layer
    // count, not the buffer capacity).
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        let mut buf = [0.5_f32; 16];
        // SAFETY: `buf` holds the 16 writable floats the call names.
        let n = unsafe { acacia_terrain3d_sample_splat(entity, 2.0, 2.0, buf.as_mut_ptr(), 16) };
        assert_eq!(n, 0, "no layers -> no weights written");
        // Untouched sentinel value.
        for w in buf {
            assert_eq!(w, 0.5);
        }
    });
}

#[test]
fn raycast_downward_into_flat_tile_hits() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        let mut hx = Slot::new(0.0_f32);
        let mut hy = Slot::new(0.0_f32);
        let mut hz = Slot::new(0.0_f32);
        let mut nx = Slot::new(0.0_f32);
        let mut ny = Slot::new(0.0_f32);
        let mut nz = Slot::new(0.0_f32);
        let mut dist = Slot::new(0.0_f32);
        let result = acacia_terrain3d_raycast(
            entity,
            2.0,
            100.0,
            2.0,
            0.0,
            -1.0,
            0.0,
            200.0,
            0.5,
            hx.out(),
            hy.out(),
            hz.out(),
            nx.out(),
            ny.out(),
            nz.out(),
            dist.out(),
        );
        assert_eq!(result, 1, "ray should hit the flat tile");
        let (hy, ny, dist) = (hy.get(), ny.get(), dist.get());
        // Flat-tile midpoint is ~50 (range 0..100, value 0x8000 ~ 0.5).
        assert!((hy - 50.0).abs() < 1.0, "hit y ~50, got {hy}");
        assert!((ny - 1.0).abs() < 0.1, "normal should be up, got {ny}");
        // Distance from y=100 to y=50 ~ 50.
        assert!((dist - 50.0).abs() < 1.0, "distance ~50, got {dist}");
    });
}

#[test]
fn raycast_upward_miss_returns_zero() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        let result = acacia_terrain3d_raycast(
            entity,
            2.0,
            -100.0,
            2.0,
            0.0,
            1.0,
            0.0,
            200.0,
            0.5,
            Out::null(),
            Out::null(),
            Out::null(),
            Out::null(),
            Out::null(),
            Out::null(),
            Out::null(),
        );
        assert_eq!(result, 0, "upward ray from below should miss");
    });
}

#[test]
fn raycast_dead_entity_returns_error() {
    let mut world = World::new();
    register_components(&mut world);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(Entity::new(99_999, 1));
        let result = acacia_terrain3d_raycast(
            entity,
            0.0,
            0.0,
            0.0,
            0.0,
            -1.0,
            0.0,
            100.0,
            0.5,
            Out::null(),
            Out::null(),
            Out::null(),
            Out::null(),
            Out::null(),
            Out::null(),
            Out::null(),
        );
        assert_eq!(result, -1);
    });
}

#[test]
fn get_tile_world_size_matches_fixture() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        let ws = acacia_terrain3d_get_tile_world_size(entity);
        assert_eq!(ws, 4.0);
    });
}

use super::*;

mod rand_simple {
    pub fn next(state: u64) -> u64 {
        state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407)
    }
}

#[test]
fn tile_centre_xz_translates_by_world_origin() {
    // Tile (0,0) of a 64m-tile-size terrain placed at world
    // (100, 50) has its centre at (100 + 32, 50 + 32) =
    // (132, 82), not (32, 32).
    let centre = tile_centre_xz(UVec2::ZERO, 64.0, glam::Vec2::new(100.0, 50.0));
    assert_eq!(centre, (132.0, 82.0));
}

#[test]
fn tile_centre_xz_at_origin_is_grid_relative() {
    // A zero origin positions the centre at coord * tile_size + half.
    let centre = tile_centre_xz(UVec2::new(3, 2), 128.0, glam::Vec2::ZERO);
    assert_eq!(centre, (3.0 * 128.0 + 64.0, 2.0 * 128.0 + 64.0));
}

// -----------------------------------------------------------------
// Pure decision function (covers Phase Gate hysteresis property)
// -----------------------------------------------------------------

#[test]
fn unloaded_inside_load_radius_begins_loading() {
    let cfg = config_at(100.0, 20.0);
    let t = evaluate_tile_transition(TileState::Unloaded, 50.0, HandleState::NotLoaded, &cfg);
    assert_eq!(t, Some(TileTransition::BeginLoading));
}

#[test]
fn unloaded_outside_load_radius_does_nothing() {
    let cfg = config_at(100.0, 20.0);
    let t = evaluate_tile_transition(TileState::Unloaded, 150.0, HandleState::NotLoaded, &cfg);
    assert_eq!(t, None);
}

#[test]
fn loading_promotes_when_handle_finishes() {
    let cfg = config_at(100.0, 20.0);
    let t = evaluate_tile_transition(TileState::Loading, 50.0, HandleState::Loaded, &cfg);
    assert_eq!(t, Some(TileTransition::Promote(TileState::Loaded)));
}

#[test]
fn loading_past_unload_radius_cancels() {
    let cfg = config_at(100.0, 20.0);
    let t = evaluate_tile_transition(TileState::Loading, 150.0, HandleState::Loading, &cfg);
    assert_eq!(t, Some(TileTransition::Unload));
}

#[test]
fn loaded_inside_load_radius_promotes_to_active() {
    let cfg = config_at(100.0, 20.0);
    let t = evaluate_tile_transition(TileState::Loaded, 50.0, HandleState::Loaded, &cfg);
    assert_eq!(t, Some(TileTransition::Promote(TileState::Active)));
}

#[test]
fn active_inside_band_stays_put() {
    let cfg = config_at(100.0, 20.0);
    // Inside unload radius (load + hysteresis = 120).
    let t = evaluate_tile_transition(TileState::Active, 115.0, HandleState::Loaded, &cfg);
    assert_eq!(t, None);
}

#[test]
fn active_past_unload_radius_unloads() {
    let cfg = config_at(100.0, 20.0);
    let t = evaluate_tile_transition(TileState::Active, 125.0, HandleState::Loaded, &cfg);
    assert_eq!(t, Some(TileTransition::Unload));
}

#[test]
fn nearest_source_ignores_invalid_positions_and_selects_closest() {
    let sources = [
        Vec3::new(f32::NAN, 0.0, 0.0),
        Vec3::new(100.0, 40.0, 100.0),
        Vec3::new(13.0, -500.0, 14.0),
    ];
    let distance = nearest_source_xz_distance(&sources, (10.0, 10.0)).unwrap();
    assert!((distance - 5.0).abs() < f32::EPSILON);
    assert_eq!(nearest_source_xz_distance(&[], (10.0, 10.0)), None);
}

#[test]
fn source_index_matches_linear_nearest_across_cell_boundaries() {
    let sources = [
        Vec3::new(-100.1, 0.0, -0.1),
        Vec3::new(0.1, 0.0, 0.1),
        Vec3::new(100.1, 0.0, 99.9),
        Vec3::new(200.1, 0.0, 100.1),
    ];
    let max_distance = 100.0;
    let index = TerrainStreamingSourceIndex::new(&sources, max_distance);
    let points = [
        (-0.1, -0.1),
        (99.9, 99.9),
        (100.0, 100.0),
        (199.9, 100.0),
        (300.2, 100.1),
    ];

    for point in points {
        let linear = nearest_source_xz_distance(&sources, point).unwrap();
        let indexed = index.distance_or_infinity(point);
        if linear <= max_distance {
            assert!(
                (indexed - linear).abs() < 1.0e-4,
                "indexed {indexed} != linear {linear} at {point:?}"
            );
        } else {
            assert!(indexed.is_infinite(), "{point:?} should be out of range");
        }
    }
}

/// Phase Gate property: hysteresis prevents oscillation. Walk a
/// camera across the boundary in 3 steps and assert the tile
/// transitions in/out only at the spec-defined radii.
#[test]
fn hysteresis_band_prevents_oscillation() {
    let cfg = config_at(100.0, 20.0);

    // Step 1: just inside load radius -> begins loading.
    let s1 = evaluate_tile_transition(TileState::Unloaded, 99.0, HandleState::NotLoaded, &cfg);
    assert_eq!(s1, Some(TileTransition::BeginLoading));

    // Step 2: just past load radius but still inside hysteresis band -> no unload.
    // Tile is now Active (assume the load/promote happened off-screen).
    let s2 = evaluate_tile_transition(TileState::Active, 101.0, HandleState::Loaded, &cfg);
    assert_eq!(s2, None);

    // Step 3: still inside unload band (load + margin - 1 = 119) -> no unload.
    let s3 = evaluate_tile_transition(TileState::Active, 119.0, HandleState::Loaded, &cfg);
    assert_eq!(s3, None);

    // Step 4: past unload radius -> unload.
    let s4 = evaluate_tile_transition(TileState::Active, 121.0, HandleState::Loaded, &cfg);
    assert_eq!(s4, Some(TileTransition::Unload));
}

// -----------------------------------------------------------------
// ECS-side wiring
// -----------------------------------------------------------------

#[test]
fn spawn_tiles_creates_one_child_per_grid_cell() {
    let mut world = World::new();
    register(&mut world);
    let terrain_entity = world.spawn();
    world.add_component(
        terrain_entity,
        terrain_with(UVec2::new(2, 3), 100.0, StreamingConfig::default()),
    );
    let spawned = spawn_tiles_for_terrain(&mut world, terrain_entity);
    assert_eq!(spawned, 6);

    let children = world
        .get_component::<Children>(terrain_entity)
        .expect("children registered");
    assert_eq!(children.0.len(), 6);

    let mut coords: Vec<UVec2> = children
        .0
        .iter()
        .map(|c| world.get_component::<TerrainTile>(*c).unwrap().coord)
        .collect();
    coords.sort_by_key(|c| (c.y, c.x));
    let expected: Vec<UVec2> = (0..3)
        .flat_map(|y| (0..2).map(move |x| UVec2::new(x, y)))
        .collect();
    assert_eq!(coords, expected);
}

#[test]
fn spawn_tiles_is_idempotent_on_repeat_call() {
    let mut world = World::new();
    register(&mut world);
    let terrain_entity = world.spawn();
    world.add_component(
        terrain_entity,
        terrain_with(UVec2::new(2, 2), 100.0, StreamingConfig::default()),
    );
    let first = spawn_tiles_for_terrain(&mut world, terrain_entity);
    let second = spawn_tiles_for_terrain(&mut world, terrain_entity);
    assert_eq!(first, 4);
    assert_eq!(second, 0);
    let children = world.get_component::<Children>(terrain_entity).unwrap();
    assert_eq!(children.0.len(), 4);
}

#[test]
fn streaming_system_transitions_tile_to_loading_inside_load_radius() {
    let mut world = World::new();
    register(&mut world);
    let cfg = config_at(1000.0, 100.0);
    let terrain_entity = world.spawn();
    world.add_component(terrain_entity, terrain_with(UVec2::new(1, 1), 256.0, cfg));

    // Camera at the centre of tile (0, 0) -> distance 0.
    terrain_streaming_system(&mut world, Vec3::new(128.0, 0.0, 128.0));

    let children = world.get_component::<Children>(terrain_entity).unwrap();
    assert_eq!(children.0.len(), 1);
    let tile = world
        .get_component::<TerrainTile>(children.0[0])
        .expect("tile");
    assert_eq!(tile.state, TileState::Loading);
    assert!(tile.tile_data.is_some());
}

#[test]
fn multi_source_streaming_loads_disjoint_regions() {
    let mut world = World::new();
    register(&mut world);
    let terrain_entity = world.spawn();
    world.add_component(
        terrain_entity,
        terrain_with(UVec2::new(3, 1), 100.0, config_at(25.0, 10.0)),
    );

    terrain_streaming_system_with_sources(
        &mut world,
        &[Vec3::new(50.0, 0.0, 50.0), Vec3::new(250.0, 0.0, 50.0)],
    );

    let children = world.get_component::<Children>(terrain_entity).unwrap();
    let mut states = children
        .0
        .iter()
        .map(|entity| {
            let tile = world.get_component::<TerrainTile>(*entity).unwrap();
            (tile.coord.x, tile.state, tile.target_mip)
        })
        .collect::<Vec<_>>();
    states.sort_by_key(|(x, _, _)| *x);
    assert_eq!(
        states,
        vec![
            (0, TileState::Loading, 0),
            (1, TileState::Unloaded, 2),
            (2, TileState::Loading, 0),
        ]
    );
}

#[test]
fn empty_source_set_unloads_streamed_tiles() {
    let mut world = World::new();
    register(&mut world);
    let terrain_entity = world.spawn();
    world.add_component(
        terrain_entity,
        terrain_with(UVec2::ONE, 100.0, config_at(100.0, 20.0)),
    );
    spawn_tiles_for_terrain(&mut world, terrain_entity);
    let tile_entity = world.get_component::<Children>(terrain_entity).unwrap().0[0];
    let mut tile = world
        .get_component::<TerrainTile>(tile_entity)
        .map(|tile| tile.clone())
        .unwrap();
    tile.state = TileState::Active;
    let handle = Handle::<TileData>::new(AssetId::new());
    handle.set_loading();
    tile.tile_data = Some(handle);
    world.add_component(tile_entity, tile);

    terrain_streaming_system_with_sources(&mut world, &[]);

    let tile = world.get_component::<TerrainTile>(tile_entity).unwrap();
    assert_eq!(tile.state, TileState::Unloaded);
    assert!(tile.tile_data.is_none());
    assert_eq!(tile.target_mip, 2);
}

#[test]
fn streaming_system_unloads_far_active_tile() {
    let mut world = World::new();
    register(&mut world);
    let cfg = config_at(100.0, 20.0);
    let terrain_entity = world.spawn();
    world.add_component(terrain_entity, terrain_with(UVec2::new(1, 1), 100.0, cfg));

    spawn_tiles_for_terrain(&mut world, terrain_entity);
    let tile_entity = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0[0])
        .unwrap();
    let mut tile = world
        .get_component::<TerrainTile>(tile_entity)
        .map(|tile| tile.clone())
        .unwrap();
    tile.state = TileState::Active;
    let synthetic = Handle::<TileData>::new(AssetId::new());
    synthetic.set_loading();
    tile.tile_data = Some(synthetic);
    world.add_component(tile_entity, tile);

    // Camera placed far past unload band.
    terrain_streaming_system(&mut world, Vec3::new(10_000.0, 0.0, 10_000.0));

    let tile_after = world.get_component::<TerrainTile>(tile_entity).unwrap();
    assert_eq!(tile_after.state, TileState::Unloaded);
    assert!(tile_after.tile_data.is_none());
}

/// Script-created tiles are caller-owned: the distance-streaming
/// system must never evict them, even when the camera is far past
/// the unload band. A streamed tile in the identical position with
/// the identical state would be unloaded (see
/// `streaming_system_unloads_far_active_tile`); only the `scripted`
/// marker keeps this one resident.
#[test]
fn streaming_system_never_unloads_scripted_tile() {
    let mut world = World::new();
    register(&mut world);
    let cfg = config_at(100.0, 20.0);
    let terrain_entity = world.spawn();
    world.add_component(terrain_entity, terrain_with(UVec2::new(1, 1), 100.0, cfg));

    spawn_tiles_for_terrain(&mut world, terrain_entity);
    let tile_entity = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0[0])
        .unwrap();
    let mut tile = world
        .get_component::<TerrainTile>(tile_entity)
        .map(|tile| tile.clone())
        .unwrap();
    tile.state = TileState::Active;
    tile.scripted = true;
    let synthetic = Handle::<TileData>::new(AssetId::new());
    synthetic.set_loading();
    synthetic.set_loaded(stub_tile_data(tile.coord));
    tile.tile_data = Some(synthetic);
    world.add_component(tile_entity, tile);

    // Camera placed far past the unload band — a streamed tile
    // would unload here.
    terrain_streaming_system(&mut world, Vec3::new(10_000.0, 0.0, 10_000.0));

    let tile_after = world.get_component::<TerrainTile>(tile_entity).unwrap();
    assert_eq!(
        tile_after.state,
        TileState::Active,
        "scripted tile must stay Active regardless of camera distance",
    );
    assert!(
        tile_after.tile_data.is_some(),
        "scripted tile must keep its content handle",
    );
    assert!(tile_after.scripted, "scripted marker must be preserved");
}

/// The GPU memory-budget evictor must also skip script-created
/// tiles. A 1 MB budget over a 4x4 grid of 513x513 tiles would
/// otherwise demote every `Active` tile to `Loaded` (see
/// `memory_budget_evicts_active_tiles_until_under_limit`). With one
/// tile marked `scripted`, that tile alone must remain `Active`
/// while the streamed siblings are demoted.
#[test]
fn memory_budget_never_evicts_scripted_tile() {
    let mut world = World::new();
    register(&mut world);
    let terrain_entity = world.spawn();
    let terrain = terrain_with_loaded_data(UVec2::new(4, 4), 256.0, 1, 513, 1);
    world.add_component(terrain_entity, terrain);
    spawn_tiles_for_terrain(&mut world, terrain_entity);
    force_all_active(&mut world, terrain_entity);

    // Pin tile (0, 0) as a script-created tile.
    let children: Vec<Entity> = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0.iter().copied().collect())
        .unwrap_or_default();
    let scripted_entity = *children
        .iter()
        .find(|c| world.get_component::<TerrainTile>(**c).unwrap().coord == UVec2::ZERO)
        .expect("tile (0,0)");
    let mut scripted = world
        .get_component::<TerrainTile>(scripted_entity)
        .map(|tile| tile.clone())
        .unwrap();
    scripted.scripted = true;
    world.add_component(scripted_entity, scripted);

    terrain_streaming_system(&mut world, Vec3::new(512.0, 0.0, 512.0));

    // The scripted tile survives.
    let scripted_after = world.get_component::<TerrainTile>(scripted_entity).unwrap();
    assert_eq!(
        scripted_after.state,
        TileState::Active,
        "memory budget must not evict a scripted tile",
    );
    assert!(scripted_after.scripted);

    // Every other (streamed) tile was demoted out of Active under
    // the 1 MB budget.
    let streamed_active = children
        .iter()
        .filter(|c| **c != scripted_entity)
        .filter(|c| world.get_component::<TerrainTile>(**c).unwrap().state == TileState::Active)
        .count();
    assert_eq!(
        streamed_active, 0,
        "streamed tiles should have been demoted under the 1 MB budget",
    );
}

/// Phase Gate property: TileState transitions only follow spec
/// edges. Drive the streaming system across many random camera
/// jumps and assert every observed transition is allowed.
#[test]
fn state_machine_obeys_spec_transitions_under_random_camera_walks() {
    use rand_simple::next;
    let mut world = World::new();
    register(&mut world);
    let cfg = config_at(150.0, 30.0);
    let terrain_entity = world.spawn();
    world.add_component(terrain_entity, terrain_with(UVec2::new(2, 2), 100.0, cfg));

    spawn_tiles_for_terrain(&mut world, terrain_entity);
    let children: Vec<Entity> = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0.iter().copied().collect())
        .unwrap();
    let mut prev_states: Vec<TileState> = children
        .iter()
        .map(|c| world.get_component::<TerrainTile>(*c).unwrap().state)
        .collect();

    let mut seed = 0xDEADBEEFu64;
    for tick in 0..200 {
        seed = next(seed);
        let cam_x = (((seed >> 33) as f32) / (1u32 << 31) as f32) * 800.0 - 400.0;
        seed = next(seed);
        let cam_z = (((seed >> 33) as f32) / (1u32 << 31) as f32) * 800.0 - 400.0;

        terrain_streaming_system(&mut world, Vec3::new(cam_x, 0.0, cam_z));

        // Asset arrives at random ticks; emulate the loader catalog
        // marking the handle Loaded once it's been Loading for a
        // while.
        for child in &children {
            let tile = world
                .get_component::<TerrainTile>(*child)
                .map(|tile| tile.clone())
                .unwrap();
            if tile.state == TileState::Loading {
                if let Some(handle) = &tile.tile_data {
                    if tick % 3 == 0 {
                        handle.set_loaded(stub_tile_data(tile.coord));
                    }
                }
            }
        }

        // Verify every per-tile transition is legal.
        for (i, child) in children.iter().enumerate() {
            let next = world.get_component::<TerrainTile>(*child).unwrap().state;
            assert!(
                prev_states[i].can_transition_to(next),
                "tile {i}: illegal {:?} -> {:?} at tick {tick}",
                prev_states[i],
                next,
            );
            prev_states[i] = next;
        }
    }
}

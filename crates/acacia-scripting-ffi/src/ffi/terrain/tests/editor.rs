// -----------------------------------------------------------------
// Authoring (write-side) FFI tests
// -----------------------------------------------------------------

/// Larger terrain fixture for editor tests: a single 17x17 tile
/// spanning 64 m. The 4x4 fixture used by the read-side tests is
/// too coarse for the sculpt tools — at radius 4 m and a ~1.3 m
/// texel pitch, the brush rect collapses to fewer than a handful
/// of texels, hiding effects in rounding error.
fn editor_terrain_data() -> TerrainData {
    TerrainData {
        grid_size: UVec2::new(1, 1),
        tile_world_size: 64.0,
        height_range: (0.0, 100.0),
        heightmap_resolution: 17,
        heightmap_format: HeightmapFormat::R16Unorm,
        splatmap_resolution: 17,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_groups_membership: u32::MAX,
        collision_groups_filter: u32::MAX,
        tile_path_prefix: String::new(),
    }
}

fn editor_flat_tile() -> TerrainTileData {
    // 17x17 R16Unorm, all texels at midpoint (raw 0x8000 ->
    // height 50.0 with the (0, 100) range).
    let count = 17 * 17;
    let mut bytes = Vec::with_capacity(count * 2);
    for _ in 0..count {
        bytes.extend_from_slice(&0x8000u16.to_le_bytes());
    }
    TerrainTileData {
        coord: UVec2::ZERO,
        heightmap: bytes,
        heightmap_mips: Vec::new(),
        // One RGBA8 splatmap (covers layers 0..3). Initial
        // weights: (255, 0, 0, 0) so paint-into-channel-1 has
        // weight to move out of channel 0.
        splatmaps: vec![{
            let mut s = Vec::with_capacity(count * 4);
            for _ in 0..count {
                s.extend_from_slice(&[255, 0, 0, 0]);
            }
            s
        }],
        hole_mask: HoleMask::new(17),
        detail_density: Vec::new(),
        // Precomputed-normals chunk left empty so the fragment
        // shader falls back to the central-difference gradient.
        normal_map: Vec::new(),
    }
}

fn spawn_editor_terrain(world: &mut World) -> (Entity, Handle<TerrainTileData>) {
    spawn_editor_terrain_at(world, glam::Vec2::ZERO)
}

fn spawn_editor_terrain_at(
    world: &mut World,
    world_origin_xz: glam::Vec2,
) -> (Entity, Handle<TerrainTileData>) {
    let data_handle = Handle::<TerrainData>::new(AssetId::new());
    data_handle.set_loading();
    data_handle.set_loaded(editor_terrain_data());
    let terrain_entity = world.spawn();
    world.add_component(
        terrain_entity,
        Terrain {
            terrain_data: data_handle,
            grid_size: UVec2::new(1, 1),
            tile_world_size: 64.0,
            world_origin_xz,
            streaming_config: StreamingConfig {
                load_distance: 1_000.0,
                hysteresis_margin: 100.0,
                memory_budget_mb: 0,
                max_concurrent_loads: 0,
                mip_streaming: true,
                auto_save: false,
            },
            clipmap_levels: 6,
            clipmap_base_resolution: 64,
            collision_resolution: 0,
        },
    );
    let child = world.spawn();
    let tile_handle = Handle::<TerrainTileData>::new(AssetId::new());
    tile_handle.set_loading();
    tile_handle.set_loaded(editor_flat_tile());
    let tile_handle_for_test = tile_handle.clone();
    world.add_component(
        child,
        TerrainTile {
            coord: UVec2::ZERO,
            state: TileState::Active,
            tile_data: Some(tile_handle),
            dirty_region: None,
            pending_collider_rebuild: false,
            target_mip: 0,
            scripted: false,
        },
    );
    world.add_component(child, Parent(terrain_entity));
    world.add_component(terrain_entity, Children(vec![child].into()));
    (terrain_entity, tile_handle_for_test)
}

/// Sculpt a single absolute-height step at the tile centre,
/// then sample the height at the same point and assert the
/// returned value moved toward the target. The flatten path
/// blends at full strength so one step should land on the
/// target within bilinear rounding slop.
#[test]
fn set_height_modifies_terrain() {
    let mut world = World::new();
    register_components(&mut world);
    let (terrain_entity, _) = spawn_editor_terrain(&mut world);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    // Sample first — should be midpoint (~50).
    let before = sample_height_value(entity, 32.0, 32.0).unwrap();
    assert!((before - 50.0).abs() < 0.1, "baseline midpoint: {before}");
    // Drive the centre toward 10.0 with a wide brush.
    let status = acacia_terrain_editor_set_height(entity, 32.0, 32.0, 32.0, 10.0, 0.0);
    assert_eq!(status, StatusCode::Ok);
    let after = sample_height_value(entity, 32.0, 32.0).unwrap();
    assert!(
        after < before - 10.0,
        "set_height should drive centre down: before={before}, after={after}",
    );
    assert!(
        (after - 10.0).abs() < 1.5,
        "set_height should hit target within bilinear slop: {after}",
    );
}

#[test]
fn set_height_respects_terrain_world_origin() {
    let mut world = World::new();
    register_components(&mut world);
    let (terrain_entity, _) = spawn_editor_terrain_at(&mut world, glam::Vec2::new(100.0, 50.0));
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);

    let before = sample_height_value(entity, 132.0, 82.0).unwrap();
    assert!(
        (before - 50.0).abs() < 0.1,
        "baseline midpoint at world-origin offset: {before}",
    );

    let status = acacia_terrain_editor_set_height(entity, 132.0, 82.0, 32.0, 10.0, 0.0);
    assert_eq!(status, StatusCode::Ok);

    let after = sample_height_value(entity, 132.0, 82.0).unwrap();
    assert!(
        (after - 10.0).abs() < 1.5,
        "set_height should edit the world-offset terrain centre: {after}",
    );
    assert_eq!(
        sample_height_value(entity, 32.0, 32.0),
        Err(StatusCode::InvalidArgument),
    );
}

/// Two AddHeight strokes of equal sign should produce a strictly
/// larger delta than one. The exact integer-byte slop is hard to
/// pin down (R16Unorm rounds), so we just assert monotone progress.
#[test]
fn add_height_accumulates() {
    let mut world = World::new();
    register_components(&mut world);
    let (terrain_entity, _) = spawn_editor_terrain(&mut world);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let baseline = sample_height_value(entity, 32.0, 32.0).unwrap();
    let status = acacia_terrain_editor_add_height(entity, 32.0, 32.0, 32.0, 5.0, 0.0);
    assert_eq!(status, StatusCode::Ok);
    let after_one = sample_height_value(entity, 32.0, 32.0).unwrap();
    assert!(
        after_one > baseline + 4.0,
        "first add should raise ~5m: baseline={baseline}, after_one={after_one}",
    );
    let status = acacia_terrain_editor_add_height(entity, 32.0, 32.0, 32.0, 5.0, 0.0);
    assert_eq!(status, StatusCode::Ok);
    let after_two = sample_height_value(entity, 32.0, 32.0).unwrap();
    assert!(
        after_two > after_one + 4.0,
        "second add should accumulate ~5m more: after_one={after_one}, after_two={after_two}",
    );
}

/// Paint into channel 1 (layer index 1) and verify the splatmap
/// sampled at the brush centre reports non-zero weight for that
/// layer. The fixture starts with weight (255, 0, 0, 0) so any
/// gain into channel 1 is unambiguously caused by Paint.
#[test]
fn paint_modifies_splatmap() {
    // Splatmap sampling requires a layer count to even
    // populate the response, so add 4 dummy layers to the
    // fixture's `TerrainData` before checking.
    let mut world = World::new();
    register_components(&mut world);
    // Spawn with the editor fixture, then patch the
    // `TerrainData` asset to include 4 layers so the splat FFI
    // reports a non-zero layer count.
    let (terrain_entity, _) = spawn_editor_terrain(&mut world);
    let terrain = world
        .get_component::<Terrain>(terrain_entity)
        .cloned()
        .unwrap();
    let mut data = (*terrain.terrain_data.get().unwrap()).clone();
    // 4 dummy layers — names / albedos don't matter for the
    // splat sample, only the layer count.
    for i in 0..4 {
        data.layers.push(acacia_terrain::TerrainLayer::new(
            format!("L{i}"),
            acacia_loader::Handle::<acacia_image::Image>::new(AssetId::new()),
            glam::Vec2::ONE,
        ));
    }
    terrain.terrain_data.reload_with(data);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    // Paint layer 1 (R channel idx 1) at full strength.
    let status = acacia_terrain_editor_paint(entity, 32.0, 32.0, 32.0, 1, 1.0, 0.0);
    assert_eq!(status, StatusCode::Ok);
    // Sample weights — layer 1 should now have non-zero weight,
    // layer 0 should have less than its starting full weight.
    let mut weights = [0.0_f32; 4];
    let n = unsafe { acacia_terrain_sample_splat(entity, 32.0, 32.0, weights.as_mut_ptr(), 4) };
    assert_eq!(n, 4, "expected 4 weights");
    assert!(
        weights[1] > 0.1,
        "layer 1 should have gained weight: {weights:?}",
    );
    assert!(
        weights[0] < 0.95,
        "layer 0 should have lost weight: {weights:?}",
    );
}

/// Punch a hole at the brush centre and confirm `is_hole`
/// returns 1 at the same world position.
#[test]
fn set_hole_punches_terrain() {
    let mut world = World::new();
    register_components(&mut world);
    let (terrain_entity, _) = spawn_editor_terrain(&mut world);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    // Pre-condition: solid terrain.
    let before = acacia_terrain_is_hole(entity, 32.0, 32.0);
    assert_eq!(before, 0, "should be solid before punch");
    let status = acacia_terrain_editor_set_hole(entity, 32.0, 32.0, 16.0, 1);
    assert_eq!(status, StatusCode::Ok);
    let after = acacia_terrain_is_hole(entity, 32.0, 32.0);
    assert_eq!(after, 1, "should report hole after punch");
    // Clearing the hole returns the vertex to "solid".
    let status = acacia_terrain_editor_set_hole(entity, 32.0, 32.0, 16.0, 0);
    assert_eq!(status, StatusCode::Ok);
    let cleared = acacia_terrain_is_hole(entity, 32.0, 32.0);
    assert_eq!(cleared, 0, "should be solid again after clear");
}

/// Dead entity must yield `EntityDead` without touching any tile
/// asset (smoke test that the early-out fires before the world
/// walk).
#[test]
fn editor_dead_entity_returns_entity_dead() {
    let mut world = World::new();
    register_components(&mut world);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(Entity::new(99_999, 1));
    let status = acacia_terrain_editor_set_height(entity, 0.0, 0.0, 4.0, 50.0, 0.0);
    assert_eq!(status, StatusCode::EntityDead);
}

/// Marking dirty: after a stroke step, the parent tile component's
/// `dirty_region` should be non-`None` so the upload system picks
/// the change up.
#[test]
fn editor_marks_tile_dirty() {
    let mut world = World::new();
    register_components(&mut world);
    let (terrain_entity, _) = spawn_editor_terrain(&mut world);
    // Pre-condition: no dirty region.
    let child = world.get_component::<Children>(terrain_entity).unwrap().0[0];
    assert!(world
        .get_component::<TerrainTile>(child)
        .unwrap()
        .dirty_region
        .is_none());
    {
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let status = acacia_terrain_editor_add_height(entity, 32.0, 32.0, 16.0, 5.0, 0.0);
        assert_eq!(status, StatusCode::Ok);
    }
    // Post-condition: dirty_region populated.
    assert!(
        world
            .get_component::<TerrainTile>(child)
            .unwrap()
            .dirty_region
            .is_some(),
        "stroke should mark tile dirty",
    );
}

/// Non-finite or non-positive brush radius is rejected before
/// any tile is touched.
#[test]
fn editor_rejects_invalid_brush_radius() {
    let mut world = World::new();
    register_components(&mut world);
    let (terrain_entity, _) = spawn_editor_terrain(&mut world);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let status = acacia_terrain_editor_set_height(entity, 0.0, 0.0, 0.0, 50.0, 0.0);
    assert_eq!(status, StatusCode::InvalidArgument);
    let status = acacia_terrain_editor_set_height(entity, 0.0, 0.0, f32::NAN, 50.0, 0.0);
    assert_eq!(status, StatusCode::InvalidArgument);
    let status = acacia_terrain_editor_set_height(entity, 0.0, 0.0, -1.0, 50.0, 0.0);
    assert_eq!(status, StatusCode::InvalidArgument);
}

/// `layer_index` past `MAX_LAYERS` must be rejected up front: the
/// terrain backing store is 4 splatmap chunks x 4 RGBA channels,
/// so indices 16+ can never resolve to a real splat channel. Pre-
/// fix this returned `Ok` because the underlying `PaintTool`
/// silently no-op'd, masking the bug from C# callers.
#[test]
fn paint_rejects_layer_index_past_max() {
    let mut world = World::new();
    register_components(&mut world);
    let (terrain_entity, _) = spawn_editor_terrain(&mut world);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    // MAX_LAYERS = 16; index 17 is unambiguously past the cap.
    let status = acacia_terrain_editor_paint(entity, 32.0, 32.0, 32.0, 17, 1.0, 0.0);
    assert_eq!(status, StatusCode::InvalidArgument);
    // The boundary case (index == MAX_LAYERS) is also rejected.
    let status = acacia_terrain_editor_paint(entity, 32.0, 32.0, 32.0, MAX_LAYERS as i32, 1.0, 0.0);
    assert_eq!(status, StatusCode::InvalidArgument);
}

/// The largest valid `layer_index` (`MAX_LAYERS - 1`) must pass
/// validation. The PaintTool itself silently no-ops here because
/// the fixture only has one splatmap chunk (covers layers 0..3),
/// but the FFI return value should still be `Ok` — the caller is
/// asking for a real channel index, just not one this tile
/// happens to back.
#[test]
fn paint_accepts_layer_index_15() {
    let mut world = World::new();
    register_components(&mut world);
    let (terrain_entity, _) = spawn_editor_terrain(&mut world);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let status =
        acacia_terrain_editor_paint(entity, 32.0, 32.0, 32.0, (MAX_LAYERS - 1) as i32, 1.0, 0.0);
    assert_eq!(status, StatusCode::Ok);
}

// -----------------------------------------------------------------
// Terrain tile content API (CreateTile / UpdateTile / WriteHeights /
// ReadHeights / ReleaseTile / GetTileState)
// -----------------------------------------------------------------

/// 1x1-grid, `resolution`x`resolution` terrain in `format` with an
/// empty cell (no tile entity yet). Returns the parent entity.
fn spawn_empty_terrain(world: &mut World, format: HeightmapFormat, resolution: u32) -> Entity {
    let data = TerrainData {
        grid_size: UVec2::new(1, 1),
        tile_world_size: 4.0,
        height_range: (0.0, 100.0),
        heightmap_resolution: resolution,
        heightmap_format: format,
        splatmap_resolution: resolution,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_groups_membership: u32::MAX,
        collision_groups_filter: u32::MAX,
        tile_path_prefix: String::new(),
    };
    let data_handle = Handle::<TerrainData>::new(AssetId::new());
    data_handle.set_loading();
    data_handle.set_loaded(data);
    let terrain_entity = world.spawn();
    world.add_component(
        terrain_entity,
        Terrain {
            terrain_data: data_handle,
            grid_size: UVec2::new(1, 1),
            tile_world_size: 4.0,
            world_origin_xz: glam::Vec2::ZERO,
            streaming_config: StreamingConfig {
                load_distance: 1_000.0,
                hysteresis_margin: 100.0,
                memory_budget_mb: 0,
                max_concurrent_loads: 0,
                mip_streaming: true,
                auto_save: false,
            },
            clipmap_levels: 6,
            clipmap_base_resolution: 64,
            collision_resolution: 0,
        },
    );
    terrain_entity
}

/// A ramp of distinct world heights, `resolution^2` row-major, so
/// round-trips that silently collapse rows/cols are caught.
fn ramp_heights(resolution: u32, scale: f32) -> Vec<f32> {
    let n = (resolution * resolution) as usize;
    (0..n).map(|i| (i as f32) * scale).collect()
}

/// Look up the single child tile of `terrain_entity` (panics if
/// absent) and return its (state, scripted, dirty_region) snapshot.
fn tile_snapshot(world: &World, terrain_entity: Entity) -> (TileState, bool, Option<TexelRect>) {
    let child = world
        .get_component::<Children>(terrain_entity)
        .and_then(|c| c.0.first().copied())
        .expect("tile child");
    let tile = world.get_component::<TerrainTile>(child).expect("tile");
    (tile.state, tile.scripted, tile.dirty_region)
}

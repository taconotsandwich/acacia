use super::*;
use acacia_core::{AssetId, Entity};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::world::World;
use acacia_loader::Handle;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_terrain::authoring::write_heights_region;
use acacia_terrain::{
    HeightmapFormat, HoleMask, StreamingConfig, Terrain, TerrainData, TerrainTile, TerrainTileData,
    TexelRect, TileState, MAX_LAYERS,
};
use glam::UVec2;

fn register_components(world: &mut World) {
    world.register_component::<Terrain>("Terrain");
    world.register_component::<TerrainTile>("TerrainTile");
    world.register_component::<Children>("Children");
    world.register_component::<Parent>("Parent");
}

fn flat_terrain_data() -> TerrainData {
    TerrainData {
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
        collision_groups_membership: u32::MAX,
        collision_groups_filter: u32::MAX,
        tile_path_prefix: String::new(),
    }
}

fn flat_tile() -> TerrainTileData {
    // 4x4 R16Unorm heightmap, all texels = 32_768 = 0x8000 ->
    // normalised value 0.5 -> world height ~ 50.0 (midpoint of
    // height_range = (0, 100)).
    let mut bytes = Vec::with_capacity(4 * 4 * 2);
    for _ in 0..16 {
        bytes.extend_from_slice(&0x8000u16.to_le_bytes());
    }
    TerrainTileData {
        coord: UVec2::ZERO,
        heightmap: bytes,
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(4),
        detail_density: Vec::new(),
        // `normal_map` is the precomputed-normals chunk added in
        // commit 48bc0a3d; left empty here so the test exercises
        // the fragment-shader fallback path.
        normal_map: Vec::new(),
    }
}

fn spawn_terrain(world: &mut World) -> Entity {
    let data_handle = Handle::<TerrainData>::new(AssetId::new());
    data_handle.set_loading();
    data_handle.set_loaded(flat_terrain_data());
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

fn spawn_active_tile(world: &mut World, parent: Entity) {
    let child = world.spawn();
    let tile_handle = Handle::<TerrainTileData>::new(AssetId::new());
    tile_handle.set_loading();
    tile_handle.set_loaded(flat_tile());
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
    world.add_component(child, Parent(parent));
    let mut existing_kids: Vec<acacia_core::Entity> = match world.get_component::<Children>(parent)
    {
        Some(c) => c.0.iter().copied().collect(),
        None => Vec::new(),
    };
    existing_kids.push(child);
    world.add_component(parent, Children(existing_kids.into()));
}

/// RAII wrapper that installs `world` as the FFI's current
/// world pointer for the lifetime of the test scope.
struct ScopedWorld<'a> {
    _marker: std::marker::PhantomData<&'a mut World>,
}

impl<'a> ScopedWorld<'a> {
    fn new(world: &'a mut World) -> Self {
        set_world_ptr(world as *mut World);
        Self {
            _marker: std::marker::PhantomData,
        }
    }
}

impl<'a> Drop for ScopedWorld<'a> {
    fn drop(&mut self) {
        clear_world_ptr();
    }
}

fn sample_height_value(entity: FfiEntity, world_x: f32, world_z: f32) -> Result<f32, StatusCode> {
    let mut height = f32::NAN;
    let status = unsafe { acacia_terrain_try_sample_height(entity, world_x, world_z, &mut height) };
    match status {
        StatusCode::Ok => Ok(height),
        other => Err(other),
    }
}

#[test]
fn sample_height_returns_error_for_dead_entity() {
    let mut world = World::new();
    register_components(&mut world);
    // Use an obviously-invalid entity (raw bits = 0).
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(Entity::new(99_999, 1));
    assert_eq!(
        sample_height_value(entity, 0.0, 0.0),
        Err(StatusCode::EntityDead),
    );
}

#[test]
fn sample_height_returns_error_without_terrain_component() {
    let mut world = World::new();
    register_components(&mut world);
    let bare_entity = world.spawn();
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(bare_entity);
    assert_eq!(
        sample_height_value(entity, 0.0, 0.0),
        Err(StatusCode::ComponentNotFound),
    );
}

#[test]
fn sample_height_returns_midpoint_for_flat_loaded_tile() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let result = sample_height_value(entity, 2.0, 2.0).unwrap();
    // The flat-tile fixture has every texel at value 32_768 /
    // 65_535 ~= 0.5. With height_range (0, 100) the world
    // height is ~50. Allow a few centimetres of bilinear
    // floating-point slop.
    assert!((result - 50.0).abs() < 0.1, "expected ~50, got {result}");
}

#[test]
fn sample_height_out_of_bounds_returns_error() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    // X past the grid's 4-metre extent.
    assert_eq!(
        sample_height_value(entity, 999.0, 0.0),
        Err(StatusCode::InvalidArgument),
    );
}

#[test]
fn try_sample_height_returns_status_without_sentinel() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let mut height = -1.0_f32;

    let status = unsafe { acacia_terrain_try_sample_height(entity, 2.0, 2.0, &mut height) };
    assert_eq!(status, StatusCode::Ok);
    assert!(
        (height - 50.0).abs() < 0.1,
        "expected explicit height ~50, got {height}",
    );

    let status = unsafe { acacia_terrain_try_sample_height(entity, 999.0, 0.0, &mut height) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert!(
        (height - 50.0).abs() < 0.1,
        "failed probe must not overwrite the previous explicit height: {height}",
    );
}

#[test]
fn try_sample_height_rejects_invalid_native_shape() {
    let mut world = World::new();
    register_components(&mut world);
    let bare_entity = world.spawn();
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(bare_entity);
    let mut height = 0.0_f32;

    let status = unsafe { acacia_terrain_try_sample_height(entity, 0.0, 0.0, &mut height) };
    assert_eq!(status, StatusCode::ComponentNotFound);

    let status = unsafe { acacia_terrain_try_sample_height(entity, f32::NAN, 0.0, &mut height) };
    assert_eq!(status, StatusCode::InvalidArgument);

    let status =
        unsafe { acacia_terrain_try_sample_height(entity, 0.0, 0.0, std::ptr::null_mut()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn get_height_range_writes_min_and_max() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let mut min: f32 = -1.0;
    let mut max: f32 = -1.0;
    let status = unsafe {
        acacia_terrain_get_height_range(entity, &mut min as *mut f32, &mut max as *mut f32)
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(min, 0.0);
    assert_eq!(max, 100.0);
}

#[test]
fn get_grid_size_returns_one_by_one_for_fixture() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let mut w: u32 = 0;
    let mut h: u32 = 0;
    let status =
        unsafe { acacia_terrain_get_grid_size(entity, &mut w as *mut u32, &mut h as *mut u32) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(w, 1);
    assert_eq!(h, 1);
}

#[test]
fn get_layer_count_zero_for_fixture() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let count = acacia_terrain_get_layer_count(entity);
    assert_eq!(count, 0);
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
    data_handle.set_loading();
    data_handle.set_loaded(flat_terrain_data());
    world.add_component(
        terrain_entity,
        Terrain {
            terrain_data: data_handle,
            grid_size: UVec2::new(1, 1),
            tile_world_size: 4.0,
            world_origin_xz: glam::Vec2::new(100.0, 50.0),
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
    spawn_active_tile(&mut world, terrain_entity);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    // In-bounds at world (102, 52) -> terrain-local (2, 2) ->
    // midpoint of the flat tile.
    let in_bounds = sample_height_value(entity, 102.0, 52.0).unwrap();
    assert!(
        (in_bounds - 50.0).abs() < 0.1,
        "expected ~50, got {in_bounds}",
    );
    // Out-of-bounds at world (2, 2) -> terrain-local (-98, -48) ->
    // invalid because the sampler rejects negative local coords.
    assert_eq!(
        sample_height_value(entity, 2.0, 2.0),
        Err(StatusCode::InvalidArgument),
    );
}

#[test]
fn is_hole_returns_zero_for_solid_loaded_tile() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let r = acacia_terrain_is_hole(entity, 2.0, 2.0);
    assert_eq!(r, 0, "flat tile should report solid");
}

#[test]
fn is_hole_returns_minus_one_for_oob() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let r = acacia_terrain_is_hole(entity, 999.0, 0.0);
    assert_eq!(r, -1, "OOB should report -1 (error/OOB, not hole)");
}

#[test]
fn sample_normal_returns_up_for_flat_tile() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let mut nx = 0.0_f32;
    let mut ny = 0.0_f32;
    let mut nz = 0.0_f32;
    let status = unsafe {
        acacia_terrain_sample_normal(
            entity,
            2.0,
            2.0,
            &mut nx as *mut f32,
            &mut ny as *mut f32,
            &mut nz as *mut f32,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert!(nx.abs() < 1e-3 && nz.abs() < 1e-3);
    assert!((ny - 1.0).abs() < 1e-3, "flat tile normal should be Y up");
}

#[test]
fn sample_normal_returns_error_without_fallback_for_invalid_probe() {
    let mut world = World::new();
    register_components(&mut world);
    let bare = world.spawn();
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(bare);
    let mut nx = 99.0_f32;
    let mut ny = 99.0_f32;
    let mut nz = 99.0_f32;
    let status = unsafe {
        acacia_terrain_sample_normal(
            entity,
            0.0,
            0.0,
            &mut nx as *mut f32,
            &mut ny as *mut f32,
            &mut nz as *mut f32,
        )
    };
    assert_eq!(status, StatusCode::ComponentNotFound);
    assert_eq!((nx, ny, nz), (99.0, 99.0, 99.0));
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
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let n = unsafe { acacia_terrain_sample_splat(entity, 2.0, 2.0, std::ptr::null_mut(), 0) };
    assert_eq!(n, 0);
}

#[test]
fn sample_splat_returns_error_for_invalid_probe() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let mut buf = [0.5_f32; 16];
    let n = unsafe { acacia_terrain_sample_splat(entity, 999.0, 0.0, buf.as_mut_ptr(), 16) };
    assert_eq!(n, -1);
    for w in buf {
        assert_eq!(w, 0.5);
    }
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
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let mut buf = [0.5_f32; 16];
    let n = unsafe { acacia_terrain_sample_splat(entity, 2.0, 2.0, buf.as_mut_ptr(), 16) };
    assert_eq!(n, 0, "no layers -> no weights written");
    // Untouched sentinel value.
    for w in buf {
        assert_eq!(w, 0.5);
    }
}

#[test]
fn raycast_downward_into_flat_tile_hits() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let mut hx = 0.0_f32;
    let mut hy = 0.0_f32;
    let mut hz = 0.0_f32;
    let mut nx = 0.0_f32;
    let mut ny = 0.0_f32;
    let mut nz = 0.0_f32;
    let mut dist = 0.0_f32;
    let result = unsafe {
        acacia_terrain_raycast(
            entity,
            2.0,
            100.0,
            2.0,
            0.0,
            -1.0,
            0.0,
            200.0,
            0.5,
            &mut hx as *mut f32,
            &mut hy as *mut f32,
            &mut hz as *mut f32,
            &mut nx as *mut f32,
            &mut ny as *mut f32,
            &mut nz as *mut f32,
            &mut dist as *mut f32,
        )
    };
    assert_eq!(result, 1, "ray should hit the flat tile");
    // Flat-tile midpoint is ~50 (range 0..100, value 0x8000 ~ 0.5).
    assert!((hy - 50.0).abs() < 1.0, "hit y ~50, got {hy}");
    assert!((ny - 1.0).abs() < 0.1, "normal should be up, got {ny}");
    // Distance from y=100 to y=50 ~ 50.
    assert!((dist - 50.0).abs() < 1.0, "distance ~50, got {dist}");
}

#[test]
fn raycast_upward_miss_returns_zero() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let result = unsafe {
        acacia_terrain_raycast(
            entity,
            2.0,
            -100.0,
            2.0,
            0.0,
            1.0,
            0.0,
            200.0,
            0.5,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(result, 0, "upward ray from below should miss");
}

#[test]
fn raycast_dead_entity_returns_error() {
    let mut world = World::new();
    register_components(&mut world);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(Entity::new(99_999, 1));
    let result = unsafe {
        acacia_terrain_raycast(
            entity,
            0.0,
            0.0,
            0.0,
            0.0,
            -1.0,
            0.0,
            100.0,
            0.5,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(result, -1);
}

#[test]
fn get_tile_world_size_matches_fixture() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let ws = acacia_terrain_get_tile_world_size(entity);
    assert_eq!(ws, 4.0);
}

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

#[test]
fn create_tile_fills_empty_cell_and_marks_active_scripted() {
    let res = 4u32;
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R16Unorm, res);
    let guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);

    let heights = ramp_heights(res, 1.0);
    let status = unsafe {
        acacia_terrain_create_tile(
            entity,
            0,
            0,
            heights.as_ptr(),
            heights.len() as u32,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
        )
    };
    assert_eq!(status, StatusCode::Ok);

    // Release the FFI world borrow before inspecting the world.
    drop(guard);
    let (state, scripted, dirty) = tile_snapshot(&world, terrain_entity);
    assert_eq!(state, TileState::Active, "created tile must be Active");
    assert!(scripted, "created tile must be marked scripted");
    assert_eq!(
        dirty,
        Some(TexelRect::full(res)),
        "whole-tile dirty region drives the first upload",
    );
}

#[test]
fn create_tile_on_occupied_cell_is_already_exists() {
    let res = 4u32;
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity); // occupy cell (0,0)
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);

    let heights = ramp_heights(res, 1.0);
    let status = unsafe {
        acacia_terrain_create_tile(
            entity,
            0,
            0,
            heights.as_ptr(),
            heights.len() as u32,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
        )
    };
    assert_eq!(status, StatusCode::AlreadyExists);
}

#[test]
fn create_tile_rejects_out_of_grid_and_short_heights() {
    let res = 4u32;
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R16Unorm, res);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let heights = ramp_heights(res, 1.0);

    // Coordinate outside the 1x1 grid.
    let oob = unsafe {
        acacia_terrain_create_tile(
            entity,
            5,
            0,
            heights.as_ptr(),
            heights.len() as u32,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
        )
    };
    assert_eq!(oob, StatusCode::InvalidArgument);

    // Heights too short for resolution^2.
    let short = unsafe {
        acacia_terrain_create_tile(
            entity,
            0,
            0,
            heights.as_ptr(),
            (heights.len() - 1) as u32,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
        )
    };
    assert_eq!(short, StatusCode::InvalidArgument);
}

#[test]
fn create_tile_rejects_mismatched_optional_channels() {
    let res = 4u32;
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R16Unorm, res);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let heights = ramp_heights(res, 1.0);

    // Splats present but wrong length (not the RGBA8 splat blob).
    let bad_splats = [0u8; 3];
    let status = unsafe {
        acacia_terrain_create_tile(
            entity,
            0,
            0,
            heights.as_ptr(),
            heights.len() as u32,
            bad_splats.as_ptr(),
            bad_splats.len() as u32,
            std::ptr::null(),
            0,
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);

    // Holes present but wrong length.
    let bad_holes = [0u8; 3];
    let status = unsafe {
        acacia_terrain_create_tile(
            entity,
            0,
            0,
            heights.as_ptr(),
            heights.len() as u32,
            std::ptr::null(),
            0,
            bad_holes.as_ptr(),
            bad_holes.len() as u32,
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
}

/// Round-trip: create a tile from a ramp, read the whole region
/// back, and assert every texel survives the encode/decode for both
/// heightmap formats.
#[test]
fn create_then_read_heights_round_trips_both_formats() {
    for format in [HeightmapFormat::R16Unorm, HeightmapFormat::R32Float] {
        let res = 4u32;
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_empty_terrain(&mut world, format, res);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);

        // Heights inside the (0, 100) range so R16Unorm quantisation
        // stays small.
        let heights: Vec<f32> = (0..(res * res)).map(|i| i as f32 * 5.0).collect();
        let status = unsafe {
            acacia_terrain_create_tile(
                entity,
                0,
                0,
                heights.as_ptr(),
                heights.len() as u32,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(status, StatusCode::Ok, "create failed for {format:?}");

        let mut out = vec![0.0f32; (res * res) as usize];
        let status = unsafe {
            acacia_terrain_read_heights(
                entity,
                0,
                0,
                0,
                0,
                res,
                res,
                out.as_mut_ptr(),
                out.len() as u32,
            )
        };
        assert_eq!(status, StatusCode::Ok, "read failed for {format:?}");

        // R16Unorm quantises to 1/65535 of the 100-unit range
        // (~1.5e-3); R32Float is exact.
        let tol = match format {
            HeightmapFormat::R16Unorm => 0.01,
            HeightmapFormat::R32Float => 0.0,
        };
        for (i, (got, want)) in out.iter().zip(heights.iter()).enumerate() {
            assert!(
                (got - want).abs() <= tol,
                "texel {i} mismatch for {format:?}: got {got}, want {want}",
            );
        }
    }
}

#[test]
fn write_heights_marks_only_the_written_region_dirty() {
    let res = 8u32;
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, res);
    let guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);

    let heights = ramp_heights(res, 1.0);
    unsafe {
        acacia_terrain_create_tile(
            entity,
            0,
            0,
            heights.as_ptr(),
            heights.len() as u32,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
        );
    }

    // Overwrite a 2x2 sub-rect at (1, 1) with a constant.
    let region_heights = [42.0f32; 4];
    let status = unsafe {
        acacia_terrain_write_heights(
            entity,
            0,
            0,
            1,
            1,
            2,
            2,
            region_heights.as_ptr(),
            region_heights.len() as u32,
        )
    };
    assert_eq!(status, StatusCode::Ok);

    // Read the 2x2 rect back through the FFI (still holding the
    // world borrow): every texel is 42.
    let mut out = vec![0.0f32; 4];
    let status = unsafe {
        acacia_terrain_read_heights(entity, 0, 0, 1, 1, 2, 2, out.as_mut_ptr(), out.len() as u32)
    };
    assert_eq!(status, StatusCode::Ok);
    assert!(out.iter().all(|h| (*h - 42.0).abs() < 1e-4), "got {out:?}");

    // Release the world borrow, then inspect the dirty region. It is
    // the union of the create (full tile) and the 2x2 write, so the
    // written rect must be contained.
    drop(guard);
    let (_state, _scripted, dirty) = tile_snapshot(&world, terrain_entity);
    let dirty = dirty.expect("write must leave a dirty region");
    assert!(dirty.x <= 1 && dirty.y <= 1 && dirty.x_end() >= 3 && dirty.y_end() >= 3);
}

#[test]
fn write_heights_rejects_region_outside_tile() {
    let res = 4u32;
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, res);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let heights = ramp_heights(res, 1.0);
    unsafe {
        acacia_terrain_create_tile(
            entity,
            0,
            0,
            heights.as_ptr(),
            heights.len() as u32,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
        );
    }
    // Region (3,3)+2x2 spills past the 4x4 tile.
    let region_heights = [1.0f32; 4];
    let status = unsafe {
        acacia_terrain_write_heights(
            entity,
            0,
            0,
            3,
            3,
            2,
            2,
            region_heights.as_ptr(),
            region_heights.len() as u32,
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn write_and_read_heights_require_resident_tile() {
    let res = 4u32;
    let mut world = World::new();
    register_components(&mut world);
    // Empty cell: no resident tile.
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, res);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);

    let region_heights = [1.0f32; 4];
    let write = unsafe {
        acacia_terrain_write_heights(
            entity,
            0,
            0,
            0,
            0,
            2,
            2,
            region_heights.as_ptr(),
            region_heights.len() as u32,
        )
    };
    assert_eq!(write, StatusCode::InvalidHandle);

    let mut out = vec![0.0f32; 4];
    let read = unsafe {
        acacia_terrain_read_heights(entity, 0, 0, 0, 0, 2, 2, out.as_mut_ptr(), out.len() as u32)
    };
    assert_eq!(read, StatusCode::InvalidHandle);
}

#[test]
fn update_tile_replaces_resident_content() {
    let res = 4u32;
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, res);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);

    let initial = ramp_heights(res, 1.0);
    unsafe {
        acacia_terrain_create_tile(
            entity,
            0,
            0,
            initial.as_ptr(),
            initial.len() as u32,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
        );
    }

    let replacement = vec![7.0f32; (res * res) as usize];
    let status = unsafe {
        acacia_terrain_update_tile(
            entity,
            0,
            0,
            replacement.as_ptr(),
            replacement.len() as u32,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
        )
    };
    assert_eq!(status, StatusCode::Ok);

    let mut out = vec![0.0f32; (res * res) as usize];
    unsafe {
        acacia_terrain_read_heights(
            entity,
            0,
            0,
            0,
            0,
            res,
            res,
            out.as_mut_ptr(),
            out.len() as u32,
        );
    }
    assert!(out.iter().all(|h| (*h - 7.0).abs() < 1e-4), "got {out:?}");
}

#[test]
fn update_tile_on_empty_cell_is_invalid_handle() {
    let res = 4u32;
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, res);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let heights = ramp_heights(res, 1.0);
    let status = unsafe {
        acacia_terrain_update_tile(
            entity,
            0,
            0,
            heights.as_ptr(),
            heights.len() as u32,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
        )
    };
    assert_eq!(status, StatusCode::InvalidHandle);
}

#[test]
fn get_tile_state_reports_unloaded_then_active_then_unloaded() {
    let res = 4u32;
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, res);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);

    let mut state = u32::MAX;
    let status = unsafe { acacia_terrain_get_tile_state(entity, 0, 0, &mut state) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(state, 0, "empty cell reports Unloaded");

    let heights = ramp_heights(res, 1.0);
    unsafe {
        acacia_terrain_create_tile(
            entity,
            0,
            0,
            heights.as_ptr(),
            heights.len() as u32,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
        );
    }
    let status = unsafe { acacia_terrain_get_tile_state(entity, 0, 0, &mut state) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(state, 3, "created tile reports Active");

    let status = acacia_terrain_release_tile(entity, 0, 0);
    assert_eq!(status, StatusCode::Ok);
    let status = unsafe { acacia_terrain_get_tile_state(entity, 0, 0, &mut state) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(state, 0, "released tile reports Unloaded");
}

#[test]
fn release_tile_only_evicts_scripted_tiles() {
    let mut world = World::new();
    register_components(&mut world);
    // spawn_active_tile seeds a non-scripted Active tile at (0,0).
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    let guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);

    let status = acacia_terrain_release_tile(entity, 0, 0);
    assert_eq!(
        status,
        StatusCode::InvalidHandle,
        "release must refuse to evict a streamed (non-scripted) tile",
    );

    // The streamed tile is untouched.
    drop(guard);
    let (state, scripted, _) = tile_snapshot(&world, terrain_entity);
    assert_eq!(state, TileState::Active);
    assert!(!scripted);
}

#[test]
fn release_tile_on_empty_cell_is_invalid_handle() {
    let res = 4u32;
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, res);
    let _guard = ScopedWorld::new(&mut world);
    let entity = FfiEntity::from(terrain_entity);
    let status = acacia_terrain_release_tile(entity, 0, 0);
    assert_eq!(status, StatusCode::InvalidHandle);
}

/// Determinism: encoding the same heights through `CreateTile`
/// produces a byte-identical heightmap blob across independent runs,
/// for both formats. The content path must be a pure function of the
/// inputs (no timestamps, no allocation-address leakage, etc).
#[test]
fn create_tile_blob_is_byte_identical_across_runs() {
    for format in [HeightmapFormat::R16Unorm, HeightmapFormat::R32Float] {
        let res = 8u32;
        let heights: Vec<f32> = (0..(res * res)).map(|i| (i as f32) * 0.37 + 1.0).collect();

        let encode = || -> Vec<u8> {
            let mut world = World::new();
            register_components(&mut world);
            let terrain_entity = spawn_empty_terrain(&mut world, format, res);
            let guard = ScopedWorld::new(&mut world);
            let entity = FfiEntity::from(terrain_entity);
            let status = unsafe {
                acacia_terrain_create_tile(
                    entity,
                    0,
                    0,
                    heights.as_ptr(),
                    heights.len() as u32,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                )
            };
            assert_eq!(status, StatusCode::Ok);
            // Release the FFI world borrow before reading components.
            drop(guard);
            let child = world
                .get_component::<Children>(terrain_entity)
                .and_then(|c| c.0.first().copied())
                .unwrap();
            let handle = world
                .get_component::<TerrainTile>(child)
                .unwrap()
                .tile_data
                .clone()
                .unwrap();
            handle.get().unwrap().heightmap.clone()
        };

        let first = encode();
        let second = encode();
        assert_eq!(
            first, second,
            "heightmap blob must be byte-identical for {format:?}",
        );
        // And it must match the shared sculpt-path encoder directly.
        let mut reference = vec![0u8; first.len()];
        write_heights_region(
            &mut reference,
            format,
            res,
            (0.0, 100.0),
            TexelRect::full(res),
            &heights,
        );
        assert_eq!(
            first, reference,
            "FFI blob must equal the shared encoder output for {format:?}",
        );
    }
}

use super::*;
use crate::hole_mask::HoleMask;
use acacia_core::{AssetId, Vector3};
use acacia_ecs::CollisionFilter;

fn build_tile(resolution: u32, format: HeightmapFormat) -> TerrainTileData {
    let bpt = format.bytes_per_texel();
    let bytes = vec![0u8; (resolution * resolution) as usize * bpt];
    TerrainTileData {
        coord: UVec2::ZERO,
        heightmap: bytes,
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(resolution),
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    }
}

fn ramp_tile_r16(resolution: u32) -> TerrainTileData {
    let mut bytes = Vec::with_capacity((resolution * resolution) as usize * 2);
    for _ in 0..resolution {
        for x in 0..resolution {
            let v = ((x * u16::MAX as u32) / (resolution.max(2) - 1)) as u16;
            bytes.extend_from_slice(&v.to_le_bytes());
        }
    }
    TerrainTileData {
        coord: UVec2::ZERO,
        heightmap: bytes,
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(resolution),
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    }
}

#[test]
fn flat_tile_produces_flat_heightfield() {
    let tile = build_tile(5, HeightmapFormat::R16Unorm);
    // Pass `5` (== source resolution) so the existing assertions
    // about `heights.len() == 5` still hold; the
    // collision-resolution downsample is covered by its own
    // dedicated tests below.
    let collider = create_terrain_collider(&tile, 100.0, (-50.0, 500.0), HeightmapFormat::R16Unorm, 5);
    match collider {
        ColliderShape3D::Heightfield { heights, scale } => {
            assert_eq!(heights.len(), 5);
            for row in &heights {
                assert_eq!(row.len(), 5);
                for &h in row {
                    assert!((h - -50.0).abs() < 1e-3, "expected min height, got {h}");
                }
            }
            assert_eq!(scale, Vector3::new(100.0, 1.0, 100.0));
        }
        other => panic!("expected Heightfield, got {other:?}"),
    }
}

#[test]
fn ramp_tile_produces_increasing_x_heights() {
    let tile = ramp_tile_r16(5);
    let collider = create_terrain_collider(&tile, 100.0, (0.0, 100.0), HeightmapFormat::R16Unorm, 5);
    let ColliderShape3D::Heightfield { heights, .. } = collider else {
        panic!("expected Heightfield");
    };
    // Each row should be strictly increasing in X.
    for row in &heights {
        for window in row.windows(2) {
            assert!(
                window[1] > window[0],
                "non-increasing ramp: {} -> {}",
                window[0],
                window[1],
            );
        }
    }
}

#[test]
fn hole_vertex_becomes_sentinel() {
    let mut tile = build_tile(4, HeightmapFormat::R16Unorm);
    tile.hole_mask.set_hole(2, 1, true).unwrap();
    let collider = create_terrain_collider(&tile, 100.0, (-50.0, 500.0), HeightmapFormat::R16Unorm, 4);
    let ColliderShape3D::Heightfield { heights, .. } = collider else {
        panic!("expected Heightfield");
    };
    assert_eq!(heights[1][2], HOLE_SENTINEL_HEIGHT);
    // Adjacent vertex is still solid.
    assert!(heights[1][1] != HOLE_SENTINEL_HEIGHT);
    assert!(heights[1][3] != HOLE_SENTINEL_HEIGHT);
}

/// Failure-mode test: a tile with
/// every vertex a hole produces an all-sentinel HeightField and
/// building the heightfield shape does not panic.
#[test]
fn all_holes_produces_all_sentinel_heights_without_panic() {
    let mut tile = build_tile(8, HeightmapFormat::R16Unorm);
    for y in 0..8 {
        for x in 0..8 {
            tile.hole_mask.set_hole(x, y, true).unwrap();
        }
    }
    let collider = create_terrain_collider(&tile, 256.0, (-50.0, 500.0), HeightmapFormat::R16Unorm, 8);
    let ColliderShape3D::Heightfield { heights, scale } = collider else {
        panic!("expected Heightfield");
    };
    assert_eq!(heights.len(), 8);
    for row in &heights {
        for &h in row {
            assert_eq!(h, HOLE_SENTINEL_HEIGHT);
        }
    }
    assert_eq!(scale, Vector3::new(256.0, 1.0, 256.0));
}

#[test]
fn r32_float_heightmap_decodes_raw_values() {
    let resolution: u32 = 3;
    let mut bytes = Vec::with_capacity((resolution * resolution) as usize * 4);
    for i in 0..(resolution * resolution) {
        bytes.extend_from_slice(&(i as f32 * 10.0).to_le_bytes());
    }
    let tile = TerrainTileData {
        coord: UVec2::ZERO,
        heightmap: bytes,
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(resolution),
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    };
    let collider = create_terrain_collider(
        &tile,
        100.0,
        (0.0, 100.0), // ignored for R32F
        HeightmapFormat::R32Float,
        resolution,
    );
    let ColliderShape3D::Heightfield { heights, .. } = collider else {
        panic!("expected Heightfield");
    };
    // R32Float values pass through sample_height_nearest unmodified
    // (after the height_range clamp). Our test heights 0, 10, 20...
    // all clamp to [0, 100]. Verify first and last cells.
    assert!((heights[0][0] - 0.0).abs() < 1e-3);
    assert!((heights[2][2] - 80.0).abs() < 1e-3);
}

#[test]
fn minimum_one_by_one_tile_produces_single_height() {
    // Edge case: smallest legal tile (1x1) — verifies the inner
    // loops handle the single-vertex case without underflow on
    // any of the (resolution - 1) divisions Rapier does internally.
    let tile = TerrainTileData {
        coord: UVec2::ZERO,
        heightmap: vec![0xff, 0xff],
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::from_packed(1, vec![0]).unwrap(),
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    };
    let collider = create_terrain_collider(&tile, 64.0, (-10.0, 10.0), HeightmapFormat::R16Unorm, 1);
    let ColliderShape3D::Heightfield { heights, .. } = collider else {
        panic!("expected Heightfield");
    };
    assert_eq!(heights.len(), 1);
    assert_eq!(heights[0].len(), 1);
    // u16::MAX in R16Unorm with range (-10, 10) decodes to ~10.0.
    assert!((heights[0][0] - 10.0).abs() < 1e-3);
}

#[test]
fn tile_collider_origin_translates_by_grid_coord() {
    let origin = tile_collider_origin(UVec2::new(3, 2), 128.0, glam::Vec2::ZERO);
    assert_eq!(origin, Vec3::new(384.0, 0.0, 256.0));
}

#[test]
fn tile_collider_origin_includes_terrain_world_origin() {
    // World-origin offset must add to the tile's per-coord
    // position; otherwise a terrain placed at (100, 50) would
    // have colliders at (0..n*tile_size, 0..n*tile_size).
    let origin = tile_collider_origin(UVec2::new(3, 2), 128.0, glam::Vec2::new(100.0, 50.0));
    assert_eq!(origin, Vec3::new(100.0 + 384.0, 0.0, 50.0 + 256.0));
}

#[test]
fn terrain_collider_marker_is_zero_sized_and_eq() {
    assert_eq!(std::mem::size_of::<TerrainCollider>(), 0);
    assert_eq!(TerrainCollider, TerrainCollider);
}

// ---------------------------------------------------------------
// collision_resolution downsample
// ---------------------------------------------------------------
//
// The four tests below pin the four behaviours
// of the per-terrain `collision_resolution` field: `0` -> auto
// half-res, explicit value passes through, oversized clamps down
// to the source, and the world extent is independent of the grid
// resolution. `ColliderShape3D::Heightfield::heights` in this codebase
// stores VERTICES (not cells); a source resolution of 64 with
// stride 2 produces a 32-vertex coarse grid. See the
// `flat_tile_produces_flat_heightfield` test above for the same
// convention.
//
// The `tile_world_size` argument to `create_terrain_collider` is
// a per-tile world extent in metres; it is independent of the
// collider grid resolution by design (Rapier's per-cell math
// adapts to whatever row/col count we hand it).

/// `collision_resolution = 0` resolves to `source / 2`, the
/// default.
#[test]
fn collision_resolution_zero_uses_half_heightmap_res() {
    let tile = build_tile(64, HeightmapFormat::R16Unorm);
    let collider = create_terrain_collider(&tile, 256.0, (-50.0, 500.0), HeightmapFormat::R16Unorm, 0);
    let ColliderShape3D::Heightfield { heights, .. } = collider else {
        panic!("expected Heightfield");
    };
    // 64 / 2 = 32 vertices per side.
    assert_eq!(heights.len(), 32);
    assert_eq!(heights[0].len(), 32);
}

/// An explicit `collision_resolution` value passes through (no
/// auto, no rounding) provided it is `<= source_resolution`.
#[test]
fn collision_resolution_uses_explicit_value() {
    let tile = build_tile(64, HeightmapFormat::R16Unorm);
    let collider = create_terrain_collider(&tile, 256.0, (-50.0, 500.0), HeightmapFormat::R16Unorm, 16);
    let ColliderShape3D::Heightfield { heights, .. } = collider else {
        panic!("expected Heightfield");
    };
    assert_eq!(heights.len(), 16);
    assert_eq!(heights[0].len(), 16);
}

/// A `collision_resolution` value greater than the source
/// heightmap resolution is clamped DOWN to the source — we never
/// oversample data that the tile does not actually carry.
#[test]
fn collision_resolution_clamped_to_heightmap_res() {
    let tile = build_tile(64, HeightmapFormat::R16Unorm);
    let collider = create_terrain_collider(&tile, 256.0, (-50.0, 500.0), HeightmapFormat::R16Unorm, 1024);
    let ColliderShape3D::Heightfield { heights, .. } = collider else {
        panic!("expected Heightfield");
    };
    // Falls back to the source resolution (64), not the requested
    // 1024. Otherwise the collider would index off the end of the
    // heightmap blob and either underflow or panic.
    assert_eq!(heights.len(), 64);
    assert_eq!(heights[0].len(), 64);
}

/// Downsampling the grid does NOT change the world extent of the
/// collider — the scale stays at `tile_world_size` regardless of
/// `collision_resolution`. Rapier's per-cell math compensates.
#[test]
fn collision_resolution_preserves_world_extent() {
    let tile = build_tile(64, HeightmapFormat::R16Unorm);
    let collider = create_terrain_collider(&tile, 64.0, (-50.0, 500.0), HeightmapFormat::R16Unorm, 16);
    let ColliderShape3D::Heightfield { heights, scale } = collider else {
        panic!("expected Heightfield");
    };
    // Grid is coarser…
    assert_eq!(heights.len(), 16);
    // …but the tile still covers 64m on each side.
    assert_eq!(scale, Vector3::new(64.0, 1.0, 64.0));
}

/// `resolve_collision_resolution` is the single source of truth
/// for the auto/clamp logic. Verify each branch directly so a
/// refactor of `decode_height_grid` cannot drift away from it.
#[test]
fn resolve_collision_resolution_covers_every_branch() {
    // Auto (zero) — half the source, floored at 1.
    assert_eq!(resolve_collision_resolution(0, 64), 32);
    assert_eq!(resolve_collision_resolution(0, 1), 1); // floor
    assert_eq!(resolve_collision_resolution(0, 2), 1);
    // Explicit, in-range — passes through.
    assert_eq!(resolve_collision_resolution(16, 64), 16);
    assert_eq!(resolve_collision_resolution(33, 64), 33);
    assert_eq!(resolve_collision_resolution(64, 64), 64);
    // Explicit, oversized — clamped down to source.
    assert_eq!(resolve_collision_resolution(1024, 64), 64);
    assert_eq!(resolve_collision_resolution(65, 64), 64);
    // Defensive: zero source resolution returns the non-degenerate
    // floor instead of producing an empty heightfield.
    assert_eq!(resolve_collision_resolution(0, 0), 1);
    assert_eq!(resolve_collision_resolution(8, 0), 1);
}

/// Strided sampling preserves the (0, 0) corner so adjacent tiles
/// still meet at their shared edge. A ramp in X has its lowest
/// value at column 0 — that vertex must survive the downsample.
#[test]
fn collision_resolution_downsample_keeps_origin_vertex() {
    let tile = ramp_tile_r16(64);
    let collider = create_terrain_collider(&tile, 256.0, (0.0, 100.0), HeightmapFormat::R16Unorm, 16);
    let ColliderShape3D::Heightfield { heights, .. } = collider else {
        panic!("expected Heightfield");
    };
    // ramp_tile_r16 sets v[(x, _)] = x / (resolution - 1) * u16::MAX
    // so the (0, _) column is 0 -> height ~ 0.0.
    for row in &heights {
        assert!(row[0].abs() < 1e-3, "origin column should still be ~0");
    }
}

// -----------------------------------------------------------------
// Physics material wiring
// -----------------------------------------------------------------
//
// `create_terrain_physics_props` is the bridge between the
// `TerrainData` asset and the [`Collider3D`] settings the
// `physics_sync_3d` system reads. The tests below
// pin: (1) the default values
// (`friction = 1.0`, `restitution = 0.0`, every filter bit set),
// and (2) custom values on the asset propagate through to the
// collider untouched.

fn terrain_data_fixture() -> TerrainData {
    TerrainData {
        grid_size: UVec2::new(4, 4),
        tile_world_size: 256.0,
        height_range: (-50.0, 500.0),
        heightmap_resolution: 513,
        splatmap_resolution: 513,
        layers: Vec::new(),
        heightmap_format: HeightmapFormat::R16Unorm,
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_filter: CollisionFilter {
            membership: u32::MAX,
            mask: u32::MAX,
        },
        tiles: std::collections::BTreeMap::new(),
    }
}

#[test]
fn friction_default_is_one() {
    let data = terrain_data_fixture();
    let props = create_terrain_physics_props(&data);
    assert!(
        (props.friction() - 1.0).abs() < f32::EPSILON,
        "default friction should be 1.0, got {}",
        props.friction(),
    );
}

#[test]
fn friction_propagates_from_asset() {
    let mut data = terrain_data_fixture();
    data.friction = 0.3;
    let props = create_terrain_physics_props(&data);
    assert!(
        (props.friction() - 0.3).abs() < f32::EPSILON,
        "expected friction 0.3, got {}",
        props.friction(),
    );
}

#[test]
fn restitution_default_is_zero() {
    let data = terrain_data_fixture();
    let props = create_terrain_physics_props(&data);
    assert!(
        props.restitution().abs() < f32::EPSILON,
        "default restitution should be 0.0, got {}",
        props.restitution(),
    );
}

#[test]
fn restitution_propagates_from_asset() {
    let mut data = terrain_data_fixture();
    data.restitution = 0.7;
    let props = create_terrain_physics_props(&data);
    assert!(
        (props.restitution() - 0.7).abs() < f32::EPSILON,
        "expected restitution 0.7, got {}",
        props.restitution(),
    );
}

#[test]
fn collision_filter_default_is_all() {
    let data = terrain_data_fixture();
    let props = create_terrain_physics_props(&data);
    assert_eq!(
        props.filter(),
        CollisionFilter {
            membership: u32::MAX,
            mask: u32::MAX,
        }
    );
}

#[test]
fn collision_filter_propagates_to_collider() {
    let mut data = terrain_data_fixture();
    let filter = CollisionFilter {
        membership: 0b1010,
        mask: 0b0101,
    };
    data.collision_filter = filter;
    let props = create_terrain_physics_props(&data);
    assert_eq!(props.filter(), filter);
}

// ---------------------------------------------------------------
// pending_collider_rebuild stale-latch clearing (Bug #1)
// ---------------------------------------------------------------
//
// Regression for the latch retention bug: if an `Active` tile has
// `pending_collider_rebuild == true` but `build_collider_for_tile`
// returns `None` (e.g. the tile data handle was evicted between
// the persistence and physics phases), the physics sync used to
// silently skip the tile, leaving the latch set forever. The
// persistence system would then re-encode and spawn a fresh
// write thread every tick — a thread spawn storm against a tile
// we cannot actually rebuild.
//
// The fix is `ColliderActionKind::ClearStaleRebuildLatch`: when
// the rebuild inputs are unresolvable we still consume the latch.

use acacia_ecs::hierarchy::Parent;
use acacia_loader::Handle;

use crate::components::StreamingConfig;

fn register_terrain_components(world: &mut World) {
    world.register_component::<Terrain3D>("Terrain3D");
    world.register_component::<TerrainTile>("TerrainTile");
    world.register_component::<TerrainCollider>("TerrainCollider");
    world.register_component::<Collider3D>("Collider3D");
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<Parent>("Parent");
}

fn spawn_terrain_with_loaded_data(world: &mut World) -> Entity {
    let data = TerrainData {
        grid_size: UVec2::new(1, 1),
        tile_world_size: 64.0,
        height_range: (0.0, 10.0),
        heightmap_resolution: 4,
        heightmap_format: HeightmapFormat::R16Unorm,
        splatmap_resolution: 4,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_filter: CollisionFilter {
            membership: u32::MAX,
            mask: u32::MAX,
        },
        tiles: std::collections::BTreeMap::new(),
    };
    let handle = Handle::<TerrainData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, data);
    let entity = world.spawn();
    world.add_component(
        entity,
        Terrain3D {
            terrain_data: handle,
            grid_size: UVec2::new(1, 1),
            tile_world_size: 64.0,
            world_origin_xz: glam::Vec2::ZERO,
            streaming_config: StreamingConfig::default(),
            clipmap_levels: 6,
            clipmap_base_resolution: 64,
            collision_resolution: 0,
        },
    );
    entity
}

/// Bug #1 regression: a tile whose `tile_data` handle no longer
/// resolves (e.g. evicted to `Missing` between the persistence
/// and physics phases) clears the `pending_collider_rebuild`
/// latch on the *first* sync tick. Without this guarantee the
/// persistence side would re-encode and spawn a write thread
/// every tick forever.
#[test]
fn stale_rebuild_latch_is_cleared_when_tile_data_unresolvable() {
    let mut world = World::new();
    register_terrain_components(&mut world);
    let parent = spawn_terrain_with_loaded_data(&mut world);
    let tile_entity = world.spawn();

    // Build a handle that resolves to `None` (mirrors the
    // eviction race: the tile data was loaded, then dropped
    // between systems). `set_missing` clears the inner data.
    let handle = Handle::<TerrainTileData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, build_tile(4, HeightmapFormat::R16Unorm));
    acacia_loader::engine::handle_set_missing(&handle);
    assert!(handle.get().is_none(), "fixture invariant: handle.get() must be None",);

    // The tile carries the marker (a prior tick installed the
    // collider) AND the latch (the upload system flushed a
    // dirty region this stroke).
    world.add_component(
        tile_entity,
        TerrainTile {
            coord: UVec2::ZERO,
            state: TileState::Active,
            tile_data: Some(handle),
            dirty_region: None,
            pending_collider_rebuild: true,
            target_mip: 0,
            scripted: false,
        },
    );
    world.add_component(tile_entity, Parent(parent));
    world.add_component(tile_entity, TerrainCollider);

    // One sync tick is enough — the stale latch must be cleared.
    sync_terrain_colliders_system(&mut world);

    let tile = world.get_component::<TerrainTile>(tile_entity).unwrap();
    assert!(
        !tile.pending_collider_rebuild,
        "stale pending_collider_rebuild latch should be cleared even when \
             build_collider_for_tile returns None — otherwise the persistence \
             side spawns a write thread every tick forever",
    );
}

/// A second redundant sync tick is a no-op once the latch has
/// been cleared by the prior tick — guards against a regression
/// where a stray latch reappears.
#[test]
fn cleared_stale_latch_stays_cleared_across_subsequent_ticks() {
    let mut world = World::new();
    register_terrain_components(&mut world);
    let parent = spawn_terrain_with_loaded_data(&mut world);
    let tile_entity = world.spawn();

    let handle = Handle::<TerrainTileData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, build_tile(4, HeightmapFormat::R16Unorm));
    acacia_loader::engine::handle_set_missing(&handle);

    world.add_component(
        tile_entity,
        TerrainTile {
            coord: UVec2::ZERO,
            state: TileState::Active,
            tile_data: Some(handle),
            dirty_region: None,
            pending_collider_rebuild: true,
            target_mip: 0,
            scripted: false,
        },
    );
    world.add_component(tile_entity, Parent(parent));
    world.add_component(tile_entity, TerrainCollider);

    sync_terrain_colliders_system(&mut world);
    sync_terrain_colliders_system(&mut world);
    sync_terrain_colliders_system(&mut world);

    let tile = world.get_component::<TerrainTile>(tile_entity).unwrap();
    assert!(!tile.pending_collider_rebuild);
}

#[test]
fn collider_rebuilds_when_tile_handle_reloads_without_pending_latch() {
    let mut world = World::new();
    register_terrain_components(&mut world);
    let parent = spawn_terrain_with_loaded_data(&mut world);
    let tile_entity = world.spawn();

    let tile_handle = Handle::<TerrainTileData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tile_handle);
    acacia_loader::engine::handle_set_loaded(&tile_handle, build_tile(4, HeightmapFormat::R16Unorm));

    world.add_component(
        tile_entity,
        TerrainTile {
            coord: UVec2::ZERO,
            state: TileState::Active,
            tile_data: Some(tile_handle.clone()),
            dirty_region: None,
            pending_collider_rebuild: false,
            target_mip: 0,
            scripted: false,
        },
    );
    world.add_component(tile_entity, Parent(parent));

    sync_terrain_colliders_system(&mut world);
    let ColliderShape3D::Heightfield { heights: initial, .. } = world
        .get_component::<Collider3D>(tile_entity)
        .expect("initial collider")
        .shape()
        .clone()
    else {
        panic!("expected heightfield");
    };
    assert!(initial[0][0].abs() < 1e-3);

    // Reload the tile data in place without setting pending_collider_rebuild.
    let mut updated = build_tile(4, HeightmapFormat::R16Unorm);
    for chunk in updated.heightmap.as_chunks_mut::<2>().0 {
        *chunk = (u16::MAX / 2).to_le_bytes();
    }
    assert!(acacia_loader::engine::handle_reload_with(&tile_handle, updated));

    sync_terrain_colliders_system(&mut world);
    let ColliderShape3D::Heightfield { heights: reloaded, .. } = world
        .get_component::<Collider3D>(tile_entity)
        .expect("reloaded collider")
        .shape()
        .clone()
    else {
        panic!("expected heightfield");
    };
    assert!(
        (reloaded[0][0] - 5.0).abs() < 0.1,
        "reloading tile data in place must rebuild collider without pending_collider_rebuild, got {}",
        reloaded[0][0]
    );
}

#[test]
fn collider_updates_material_scale_and_origin_when_terrain_data_reloads() {
    let mut world = World::new();
    register_terrain_components(&mut world);
    let parent = spawn_terrain_with_loaded_data(&mut world);
    let terrain_handle = world
        .get_component::<Terrain3D>(parent)
        .expect("terrain")
        .terrain_data
        .clone();
    let tile_entity = world.spawn();

    let tile_handle = Handle::<TerrainTileData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tile_handle);
    acacia_loader::engine::handle_set_loaded(&tile_handle, build_tile(4, HeightmapFormat::R16Unorm));

    world.add_component(
        tile_entity,
        TerrainTile {
            coord: UVec2::new(1, 0),
            state: TileState::Active,
            tile_data: Some(tile_handle),
            dirty_region: None,
            pending_collider_rebuild: false,
            target_mip: 0,
            scripted: false,
        },
    );
    world.add_component(tile_entity, Parent(parent));

    sync_terrain_colliders_system(&mut world);
    let before_collider = world.get_component::<Collider3D>(tile_entity).unwrap().clone();
    assert!((before_collider.friction() - 1.0).abs() < f32::EPSILON);
    assert_eq!(
        world
            .get_component::<Transform3D>(tile_entity)
            .unwrap()
            .local_position(),
        Vector3::new(64.0, 0.0, 0.0)
    );

    let mut reloaded_data = terrain_handle.get().unwrap().as_ref().clone();
    reloaded_data.tile_world_size = 128.0;
    reloaded_data.friction = 0.25;
    reloaded_data.restitution = 0.6;
    reloaded_data.collision_filter = CollisionFilter {
        membership: 0b11,
        mask: 0b10,
    };
    assert!(acacia_loader::engine::handle_reload_with(
        &terrain_handle,
        reloaded_data
    ));

    sync_terrain_colliders_system(&mut world);
    let after_collider = world.get_component::<Collider3D>(tile_entity).unwrap().clone();
    assert!((after_collider.friction() - 0.25).abs() < f32::EPSILON);
    assert!((after_collider.restitution() - 0.6).abs() < f32::EPSILON);
    assert_eq!(
        after_collider.filter(),
        CollisionFilter {
            membership: 0b11,
            mask: 0b10,
        }
    );
    let ColliderShape3D::Heightfield { scale, .. } = after_collider.shape() else {
        panic!("expected heightfield");
    };
    assert_eq!(*scale, Vector3::new(128.0, 1.0, 128.0));
    assert_eq!(
        world
            .get_component::<Transform3D>(tile_entity)
            .unwrap()
            .local_position(),
        Vector3::new(128.0, 0.0, 0.0)
    );
}

mod enablement;

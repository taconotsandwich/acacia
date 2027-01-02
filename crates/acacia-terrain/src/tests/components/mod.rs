use super::*;
use crate::engine::terrain3d::TerrainDataHandle;

#[test]
fn streaming_config_defaults_satisfy_hysteresis_invariant() {
    let config = StreamingConfig::default();
    assert!(config.hysteresis_margin > 0.0);
    assert!(config.unload_distance() > config.load_distance);
    assert_eq!(
        config.unload_distance(),
        config.load_distance + config.hysteresis_margin,
    );
}

#[test]
fn streaming_config_requires_every_v1_field() {
    let text = r#"
load_distance = 1000.0
hysteresis_margin = 128.0
memory_budget_mb = 512
max_concurrent_loads = 4
"#;
    let error = toml::from_str::<StreamingConfig>(text).expect_err("missing mip_streaming must not deserialize");
    assert!(error.to_string().contains("mip_streaming"));
}

#[test]
fn tile_transition_gate_allows_only_spec_edges() {
    use TileState::*;
    // Allowed edges.
    for (from, to) in [
        (Unloaded, Loading),
        (Loading, Loaded),
        (Loading, Unloaded),
        (Loaded, Active),
        (Loaded, Unloaded),
        (Active, Loaded),
        (Active, Unloaded),
    ] {
        assert!(
            from.can_transition_to(to),
            "spec-allowed edge {from:?} -> {to:?} was rejected",
        );
    }
    // Forbidden edges (any not listed above and not a self-loop).
    for (from, to) in [(Unloaded, Loaded), (Unloaded, Active), (Loading, Active)] {
        assert!(
            !from.can_transition_to(to),
            "forbidden edge {from:?} -> {to:?} was allowed",
        );
    }
}

#[test]
fn self_loop_transitions_are_idempotently_allowed() {
    for state in [
        TileState::Unloaded,
        TileState::Loading,
        TileState::Loaded,
        TileState::Active,
    ] {
        assert!(state.can_transition_to(state));
    }
}

#[test]
fn terrain_tile_unloaded_constructor_starts_at_unloaded() {
    let tile = TerrainTile::unloaded(UVec2::new(3, 4));
    assert_eq!(tile.coord, UVec2::new(3, 4));
    assert_eq!(tile.state, TileState::Unloaded);
    assert!(tile.tile_data.is_none());
    assert!(tile.dirty_region.is_none());
}

// -----------------------------------------------------------------
// TexelRect
// -----------------------------------------------------------------

#[test]
fn texel_rect_empty_constants() {
    assert!(TexelRect::EMPTY.is_empty());
    assert_eq!(TexelRect::EMPTY.width, 0);
    assert_eq!(TexelRect::EMPTY.height, 0);
    assert!(!TexelRect::single(3, 4).is_empty());
    assert_eq!(TexelRect::single(3, 4).width, 1);
    assert_eq!(TexelRect::single(3, 4).height, 1);
}

#[test]
fn texel_rect_full_covers_resolution() {
    let r = TexelRect::full(65);
    assert_eq!(r.x, 0);
    assert_eq!(r.y, 0);
    assert_eq!(r.width, 65);
    assert_eq!(r.height, 65);
    assert_eq!(r.x_end(), 65);
    assert_eq!(r.y_end(), 65);
}

#[test]
fn texel_rect_union_with_empty_returns_other() {
    let r = TexelRect::new(3, 4, 5, 6);
    assert_eq!(r.union(TexelRect::EMPTY), r);
    assert_eq!(TexelRect::EMPTY.union(r), r);
    assert_eq!(TexelRect::EMPTY.union(TexelRect::EMPTY), TexelRect::EMPTY);
}

#[test]
fn texel_rect_union_grows_bounding_box() {
    let a = TexelRect::new(2, 2, 3, 3); // [2,5) x [2,5)
    let b = TexelRect::new(4, 1, 2, 2); // [4,6) x [1,3)
    let u = a.union(b);
    // Union: [2,6) x [1,5)
    assert_eq!(u, TexelRect::new(2, 1, 4, 4));
}

#[test]
fn texel_rect_union_is_commutative() {
    let a = TexelRect::new(1, 1, 4, 2);
    let b = TexelRect::new(3, 4, 2, 3);
    assert_eq!(a.union(b), b.union(a));
}

#[test]
fn texel_rect_clip_to_resolution() {
    // Rect fits entirely inside -> unchanged.
    let r = TexelRect::new(2, 2, 3, 3);
    assert_eq!(r.clip_to(10), r);
    // Right edge exceeds resolution -> width clipped.
    let r = TexelRect::new(8, 8, 5, 5);
    let clipped = r.clip_to(10);
    assert_eq!(clipped, TexelRect::new(8, 8, 2, 2));
    // Rect entirely outside -> empty (x clamps to res-1,
    // x_end clamps to res, width becomes 0/positive).
    let r = TexelRect::new(20, 20, 5, 5);
    let clipped = r.clip_to(10);
    assert!(clipped.is_empty());
}

#[test]
fn texel_rect_clip_to_zero_resolution_is_empty() {
    let r = TexelRect::new(2, 2, 3, 3);
    assert!(r.clip_to(0).is_empty());
}

#[test]
fn texel_rect_saturates_on_overflow() {
    // Overflow guard: width = u32::MAX with x = 100 should not
    // panic on `x + width`; x_end clamps to u32::MAX.
    let r = TexelRect::new(100, 0, u32::MAX, 1);
    assert_eq!(r.x_end(), u32::MAX);
}

#[test]
fn mark_dirty_replaces_none_with_rect() {
    let mut tile = TerrainTile::unloaded(UVec2::ZERO);
    let rect = TexelRect::new(2, 3, 4, 5);
    tile.mark_dirty(rect);
    assert_eq!(tile.dirty_region, Some(rect));
}

#[test]
fn mark_dirty_unions_with_existing_rect() {
    let mut tile = TerrainTile::unloaded(UVec2::ZERO);
    tile.mark_dirty(TexelRect::new(2, 2, 3, 3));
    tile.mark_dirty(TexelRect::new(4, 1, 2, 2));
    // Same as a/b in texel_rect_union_grows_bounding_box.
    assert_eq!(tile.dirty_region, Some(TexelRect::new(2, 1, 4, 4)));
}

// -----------------------------------------------------------------
// Terrain3D collider material and collision filter
// -----------------------------------------------------------------

fn loaded_filter() -> CollisionFilter {
    CollisionFilter::new(0b0101, 0b0011)
}

fn terrain_with_loaded_physics() -> Terrain3D {
    let data = TerrainData {
        grid_size: UVec2::new(2, 2),
        tile_world_size: 64.0,
        height_range: (0.0, 10.0),
        heightmap_resolution: 5,
        splatmap_resolution: 5,
        layers: Vec::new(),
        heightmap_format: acacia_core::HeightmapFormat::R16Unorm,
        collision_resolution: 0,
        friction: 0.25,
        restitution: 0.75,
        collision_filter: loaded_filter(),
        tiles: std::collections::BTreeMap::new(),
    };
    let handle = Handle::<TerrainData>::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, data);
    Terrain3D::default().with_terrain_data_handle(handle)
}

#[test]
fn collider_material_and_filter_read_the_loaded_terrain_data() {
    let terrain = terrain_with_loaded_physics();
    assert_eq!(terrain.friction(), Some(0.25));
    assert_eq!(terrain.restitution(), Some(0.75));
    assert_eq!(terrain.collision_filter(), Some(loaded_filter()));
}

#[test]
fn collider_material_and_filter_are_absent_until_the_terrain_data_loads() {
    let terrain = Terrain3D::default();
    assert_eq!(terrain.friction(), None);
    assert_eq!(terrain.restitution(), None);
    assert_eq!(terrain.collision_filter(), None);
}

#[test]
fn grid_and_tile_size_read_from_loaded_terrain_data() {
    let unloaded = Terrain3D::default();
    assert_eq!(unloaded.grid_size(), acacia_core::Vector2Int::ZERO);
    assert_eq!(unloaded.tile_world_size(), 256.0);

    let loaded = terrain_with_loaded_physics();
    assert_eq!(loaded.grid_size(), acacia_core::Vector2Int::new(2, 2));
    assert_eq!(loaded.tile_world_size(), 64.0);
}

#[test]
fn a_refused_terrain_setting_names_its_reason_and_keeps_the_value() {
    use acacia_core::Vector2;

    use crate::{StreamingConfig, Terrain3D, Terrain3DError};

    let mut terrain = Terrain3D::default();
    let (levels, collision) = (terrain.clipmap_levels(), terrain.collision_resolution());
    let streaming = StreamingConfig::default();
    for (refusal, reason) in [
        (terrain.set_clipmap_levels(0), Terrain3DError::ClipmapLevels),
        (
            terrain.set_clipmap_base_resolution(0),
            Terrain3DError::ClipmapBaseResolution,
        ),
        (
            terrain.set_clipmap_base_resolution(crate::MAX_BASE_RESOLUTION + 1),
            Terrain3DError::ClipmapBaseResolution,
        ),
        (terrain.set_collision_resolution(3), Terrain3DError::CollisionResolution),
        (
            terrain.set_world_origin_xz(Vector2::new(f32::NAN, 0.0)),
            Terrain3DError::NonFiniteWorldOrigin,
        ),
        (
            terrain.set_streaming_config(streaming.with_load_distance(-1.0)),
            Terrain3DError::StreamingDistance,
        ),
        (
            terrain.set_streaming_config(streaming.with_load_distance(f32::MAX).with_hysteresis_margin(f32::MAX)),
            Terrain3DError::UnloadDistance,
        ),
        (
            terrain.set_streaming_config(streaming.with_max_concurrent_loads(0)),
            Terrain3DError::ZeroConcurrentLoads,
        ),
    ] {
        assert_eq!(refusal, Err(reason));
    }
    assert_eq!(terrain.clipmap_levels(), levels);
    assert_eq!(terrain.collision_resolution(), collision);
    assert_eq!(terrain.world_origin_xz(), Vector2::ZERO);
}

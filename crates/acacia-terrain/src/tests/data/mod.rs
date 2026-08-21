use super::*;

fn fixture(format: HeightmapFormat) -> TerrainData {
    TerrainData {
        grid_size: UVec2::new(4, 4),
        tile_world_size: 256.0,
        height_range: (-50.0, 500.0),
        heightmap_resolution: 513,
        splatmap_resolution: 513,
        layers: Vec::new(),
        heightmap_format: format,
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_groups_membership: u32::MAX,
        collision_groups_filter: u32::MAX,
        tile_path_prefix: String::new(),
    }
}

#[test]
fn tile_asset_key_returns_none_for_empty_prefix() {
    let data = fixture(HeightmapFormat::R16Unorm);
    assert!(data.tile_path_prefix.is_empty());
    assert!(data.tile_asset_key(UVec2::new(2, 3)).is_none());
}

#[test]
fn tile_asset_key_formats_x_y_suffix() {
    let mut data = fixture(HeightmapFormat::R16Unorm);
    data.tile_path_prefix = "assets/terrain/world".to_string();
    assert_eq!(
        data.tile_asset_key(UVec2::new(0, 0)).as_deref(),
        Some("assets/terrain/world-x0-y0.terrain-tile"),
    );
    assert_eq!(
        data.tile_asset_key(UVec2::new(3, 7)).as_deref(),
        Some("assets/terrain/world-x3-y7.terrain-tile"),
    );
}

#[test]
fn tile_corner_and_centre_agree_with_tile_size() {
    let data = fixture(HeightmapFormat::R16Unorm);
    let (cx, cz) = data.tile_corner_xz(UVec2::new(2, 1));
    assert_eq!(cx, 512.0);
    assert_eq!(cz, 256.0);
    let (mx, mz) = data.tile_centre_xz(UVec2::new(2, 1));
    assert_eq!(mx, 512.0 + 128.0);
    assert_eq!(mz, 256.0 + 128.0);
}

#[test]
fn blob_lengths_match_spec_table() {
    // Spec "Data Size Per Tile": 513x513 R16 heightmap = 514.1 KB.
    // Our value is the exact byte count: 513 * 513 * 2 = 526 338.
    let data = fixture(HeightmapFormat::R16Unorm);
    assert_eq!(data.heightmap_blob_len(), 513 * 513 * 2);
    assert_eq!(data.splatmap_blob_len(), 513 * 513 * 4);

    let data_f32 = fixture(HeightmapFormat::R32Float);
    assert_eq!(data_f32.heightmap_blob_len(), 513 * 513 * 4);
}

#[test]
fn heightmap_format_bytes_per_texel() {
    assert_eq!(HeightmapFormat::R16Unorm.bytes_per_texel(), 2);
    assert_eq!(HeightmapFormat::R32Float.bytes_per_texel(), 4);
}

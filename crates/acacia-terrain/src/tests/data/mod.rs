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
        collision_filter: CollisionFilter {
            membership: u32::MAX,
            mask: u32::MAX,
        },
        tiles: BTreeMap::new(),
        tile_path_prefix: String::new(),
    }
}

#[test]
fn tile_asset_id_returns_none_for_unlisted_cell() {
    let data = fixture(HeightmapFormat::R16Unorm);
    assert!(data.tiles.is_empty());
    assert!(data.tile_asset_id(UVec2::new(2, 3)).is_none());
}

#[test]
fn tile_asset_id_looks_up_listed_coords() {
    let mut data = fixture(HeightmapFormat::R16Unorm);
    let origin = AssetId::new();
    let corner = AssetId::new();
    data.tiles.insert([0, 0], origin);
    data.tiles.insert([3, 7], corner);
    assert_eq!(data.tile_asset_id(UVec2::new(0, 0)), Some(origin));
    assert_eq!(data.tile_asset_id(UVec2::new(3, 7)), Some(corner));
    assert_eq!(data.tile_asset_id(UVec2::new(1, 0)), None);
}

#[test]
fn blob_lengths_match_spec_table() {
    // Data size per tile: 513x513 R16 heightmap = 514.1 KB.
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

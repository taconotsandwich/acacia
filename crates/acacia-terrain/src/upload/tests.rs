use super::*;

#[test]
fn pack_rect_rows_extracts_contiguous_payload() {
    let source: Vec<u8> = (0..16).collect();
    let rect = TexelRect::new(1, 1, 2, 2);
    assert_eq!(pack_rect_rows(&source, 4, 1, rect), vec![5, 6, 9, 10]);
}

#[test]
fn pack_rect_rows_respects_bytes_per_texel() {
    let source: Vec<u8> = (0..18).collect();
    let rect = TexelRect::new(1, 0, 2, 2);
    assert_eq!(
        pack_rect_rows(&source, 3, 2, rect),
        vec![2, 3, 4, 5, 8, 9, 10, 11]
    );
}

#[test]
fn splatmap_layer_index_packs_chunks_per_tile() {
    assert_eq!(splatmap_layer_index(0, 0), 0);
    assert_eq!(splatmap_layer_index(0, 3), 3);
    assert_eq!(splatmap_layer_index(1, 0), 4);
    assert_eq!(splatmap_layer_index(1, 3), 7);
    assert_eq!(splatmap_layer_index(5, 2), 22);
}

#[test]
fn splatmap_chunks_per_tile_matches_spec_maximum() {
    assert_eq!(SPLATMAP_CHUNKS_PER_TILE, 4);
}

#[test]
fn heightmap_mip_levels_are_log2_plus_one() {
    assert_eq!(heightmap_mip_levels_for(0), 1);
    assert_eq!(heightmap_mip_levels_for(1), 1);
    assert_eq!(heightmap_mip_levels_for(2), 2);
    assert_eq!(heightmap_mip_levels_for(4), 3);
    assert_eq!(heightmap_mip_levels_for(65), 7);
    assert_eq!(heightmap_mip_levels_for(1024), 11);
}

#[test]
fn array_texture_view_dimension_is_backend_neutral() {
    assert_eq!(ARRAY_TEXTURE_VIEW_DIM, TextureViewDimension::D2Array);
}

#[test]
fn heightmap_formats_map_to_rhi_formats() {
    assert_eq!(
        heightmap_texture_format(HeightmapFormat::R16Unorm),
        TextureFormat::R16Unorm
    );
    assert_eq!(
        heightmap_texture_format(HeightmapFormat::R32Float),
        TextureFormat::R32Float
    );
}

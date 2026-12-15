use acacia_core::AssetId;

fn small_tile() -> TerrainTileData {
    let resolution = 8;
    let mut mask = HoleMask::new(resolution);
    // Carve out a single hole to make the round-trip distinguish
    // between "all solid" and "loaded mask actually has data".
    mask.set_hole(3, 5, true).unwrap();
    let mut tile = TerrainTileData {
        coord: UVec2::new(2, 1),
        heightmap: (0u8..(resolution as u8 * resolution as u8))
            .flat_map(|v| [v, v.wrapping_add(0x10)])
            .collect(),
        heightmap_mips: Vec::new(),
        splatmaps: vec![
            vec![0xaa; (resolution * resolution * 4) as usize],
            vec![0x55; (resolution * resolution * 4) as usize],
        ],
        hole_mask: mask,
        detail_density: (0u8..(resolution as u8 * resolution as u8)).collect(),
        normal_map: Vec::new(),
    };
    rebuild_derived_tile_data(
        &mut tile,
        HeightmapFormat::R16Unorm,
        (0.0, 1.0),
        1.0,
    )
    .expect("derive fixture data");
    tile
}

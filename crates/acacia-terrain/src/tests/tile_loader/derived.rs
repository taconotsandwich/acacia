fn r16_grid(resolution: u32, sample: impl Fn(u32, u32) -> u16) -> Vec<u8> {
    let mut bytes = Vec::with_capacity((resolution * resolution * 2) as usize);
    for y in 0..resolution {
        for x in 0..resolution {
            bytes.extend_from_slice(&sample(x, y).to_le_bytes());
        }
    }
    bytes
}

#[test]
fn derived_data_builds_complete_mips_and_flat_normals() {
    let resolution = 9;
    let mut tile = TerrainTileData {
        coord: UVec2::ZERO,
        heightmap: r16_grid(resolution, |_, _| 32_768),
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(resolution),
        detail_density: vec![0; (resolution * resolution) as usize],
        normal_map: Vec::new(),
    };

    rebuild_derived_tile_data(
        &mut tile,
        HeightmapFormat::R16Unorm,
        (-10.0, 90.0),
        32.0,
    )
    .expect("derive");

    assert_eq!(tile.heightmap_mips.len(), 3);
    assert_eq!(tile.heightmap_mips[0].len(), 4 * 4 * 2);
    assert_eq!(tile.heightmap_mips[1].len(), 2 * 2 * 2);
    assert_eq!(tile.heightmap_mips[2].len(), 2);
    assert_eq!(tile.normal_map.len(), (resolution * resolution * 4) as usize);
    for normal in tile.normal_map.as_chunks::<4>().0 {
        assert_eq!(normal, &[128, 255, 128, 255]);
    }
}

#[test]
fn baked_normals_follow_positive_x_slope() {
    let resolution = 5;
    let heightmap = r16_grid(resolution, |x, _| (x * 16_000) as u16);
    let normals = bake_normal_map(
        &heightmap,
        resolution,
        HeightmapFormat::R16Unorm,
        (0.0, 4.0),
        4.0,
    )
    .expect("bake");
    let centre = ((2 * resolution + 2) * 4) as usize;
    assert!(normals[centre] < 128, "positive x slope must tilt toward -X");
    assert!(normals[centre + 1] > 128);
    assert_eq!(normals[centre + 2], 128);
    assert_eq!(normals[centre + 3], 255);
}

#[test]
fn derived_data_rejects_non_finite_r32_height() {
    let resolution = 2;
    let mut bytes = vec![0; (resolution * resolution * 4) as usize];
    bytes[..4].copy_from_slice(&f32::NAN.to_le_bytes());
    let error = bake_normal_map(
        &bytes,
        resolution,
        HeightmapFormat::R32Float,
        (0.0, 1.0),
        1.0,
    )
    .expect_err("NaN height must fail");
    assert!(matches!(error, TileBlobError::NonFiniteHeight { x: 0, y: 0 }));
}

#[test]
fn bake_normal_map_rejects_non_finite_height_range() {
    let resolution = 2;
    let bytes = vec![0; (resolution * resolution * 4) as usize];
    for range in [
        (f32::NEG_INFINITY, 10.0),
        (0.0, f32::INFINITY),
        (f32::NAN, 10.0),
        (0.0, f32::NAN),
    ] {
        let error = bake_normal_map(&bytes, resolution, HeightmapFormat::R32Float, range, 1.0)
            .expect_err("non-finite height range must fail");
        assert!(
            matches!(
                error,
                TileBlobError::InvalidHeightRange { min, max }
                    if min.to_bits() == range.0.to_bits() && max.to_bits() == range.1.to_bits()
            ),
            "expected InvalidHeightRange for {range:?}, got {error:?}"
        );
    }
}

#[test]
fn bake_normal_map_rejects_equal_or_inverted_height_range() {
    let resolution = 2;
    let bytes = r16_grid(resolution, |_, _| 0);
    for range in [(5.0, 5.0), (10.0, 0.0)] {
        let error = bake_normal_map(&bytes, resolution, HeightmapFormat::R16Unorm, range, 1.0)
            .expect_err("non-increasing height range must fail");
        assert!(
            matches!(
                error,
                TileBlobError::InvalidHeightRange { min, max }
                    if min == range.0 && max == range.1
            ),
            "expected InvalidHeightRange for {range:?}, got {error:?}"
        );
    }
}

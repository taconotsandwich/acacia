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

#[test]
fn bake_normal_map_with_neighbors_agrees_across_shared_borders() {
    let res = 9u32;
    let last = res - 1;
    let range = (0.0f32, 32.0f32);
    let tile_size = 32.0f32;
    let encode_h = |h: f32| -> u16 { ((h / 32.0).clamp(0.0, 1.0) * u16::MAX as f32).round() as u16 };

    // Asymmetric hill peaking near x = last on tile (0, 0) and sloping across tile (1, 0).
    let height_at = |gx: u32, gy: u32| -> f32 {
        let dx = gx as f32 - (last as f32 - 0.5);
        let dy = gy as f32 - (last as f32);
        (24.0 - (dx * dx + dy * dy).sqrt() * 2.0).max(0.0)
    };
    let hm_00 = r16_grid(res, |x, y| encode_h(height_at(x, y)));
    let hm_10 = r16_grid(res, |x, y| encode_h(height_at(x + last, y)));
    let hm_01 = r16_grid(res, |x, y| encode_h(height_at(x, y + last)));

    let n_00 = bake_normal_map_with_neighbors(
        &hm_00,
        res,
        HeightmapFormat::R16Unorm,
        range,
        tile_size,
        NeighborHeightmaps {
            right: Some(&hm_10),
            up: Some(&hm_01),
            ..Default::default()
        },
    )
    .expect("bake tile (0, 0)");
    let n_10 = bake_normal_map_with_neighbors(
        &hm_10,
        res,
        HeightmapFormat::R16Unorm,
        range,
        tile_size,
        NeighborHeightmaps {
            left: Some(&hm_00),
            ..Default::default()
        },
    )
    .expect("bake tile (1, 0)");
    let n_01 = bake_normal_map_with_neighbors(
        &hm_01,
        res,
        HeightmapFormat::R16Unorm,
        range,
        tile_size,
        NeighborHeightmaps {
            down: Some(&hm_00),
            ..Default::default()
        },
    )
    .expect("bake tile (0, 1)");

    let pixel = |buf: &[u8], x: u32, y: u32| -> [u8; 4] {
        let i = ((y * res + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    };

    // Vertical seam between (0, 0) and (1, 0) away from the corner (y < last).
    for y in 0..last {
        assert_eq!(pixel(&n_00, last, y), pixel(&n_10, 0, y), "X seam mismatch at y={y}");
    }
    // Horizontal seam between (0, 0) and (0, 1) away from the corner (x < last).
    for x in 0..last {
        assert_eq!(pixel(&n_00, x, last), pixel(&n_01, x, 0), "Z seam mismatch at x={x}");
    }

    // Invalid neighbor heightmap length must be rejected.
    let err = bake_normal_map_with_neighbors(
        &hm_00,
        res,
        HeightmapFormat::R16Unorm,
        range,
        tile_size,
        NeighborHeightmaps {
            right: Some(&[0u8; 4]),
            ..Default::default()
        },
    )
    .expect_err("short neighbor must fail");
    assert!(matches!(err, TileBlobError::PayloadLengthMismatch { .. }));

    // rebuild_derived_tile_data_with_neighbors produces the exact same normals.
    let mut tile = TerrainTileData {
        coord: UVec2::ZERO,
        heightmap: hm_00.clone(),
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(res),
        detail_density: vec![0; (res * res) as usize],
        normal_map: Vec::new(),
    };
    rebuild_derived_tile_data_with_neighbors(
        &mut tile,
        HeightmapFormat::R16Unorm,
        range,
        tile_size,
        NeighborHeightmaps {
            right: Some(&hm_10),
            up: Some(&hm_01),
            ..Default::default()
        },
    )
    .expect("rebuild with neighbors");
    assert_eq!(tile.normal_map, n_00);
}

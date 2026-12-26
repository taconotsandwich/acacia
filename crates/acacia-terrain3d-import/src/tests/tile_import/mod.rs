use super::*;
use acacia_import_support::terrain_settings::{
    TerrainImageSettings, TerrainImageSettingsError, validate_terrain_image_settings,
};
use image::{GrayImage, ImageBuffer, Luma, Rgba, RgbaImage};

#[allow(clippy::too_many_arguments)]
fn terrain_image_import_settings(
    resolution: u32,
    tile_world_size: f32,
    height_range: [f32; 2],
    format: HeightmapFormat,
    r32_height_range: [f32; 2],
    tile_coordinates: [u32; 2],
    splatmaps: Vec<String>,
    holes: String,
    hole_threshold: u8,
    detail_density: String,
    split: u32,
) -> Result<TerrainImageSettings, TerrainImageSettingsError> {
    let settings = TerrainImageSettings {
        resolution,
        tile_world_size,
        height_range,
        format,
        r32_height_range,
        tile_coordinates,
        splatmaps,
        holes,
        hole_threshold,
        detail_density,
        split,
    };
    validate_terrain_image_settings(&settings)?;
    Ok(settings)
}

fn solid_grayscale(value: u8, resolution: u32) -> DynamicImage {
    DynamicImage::ImageLuma8(ImageBuffer::from_pixel(resolution, resolution, Luma([value])))
}

fn solid_grayscale16(value: u16, resolution: u32) -> DynamicImage {
    DynamicImage::ImageLuma16(ImageBuffer::from_pixel(resolution, resolution, Luma([value])))
}

fn solid_rgba(r: u8, g: u8, b: u8, a: u8, resolution: u32) -> DynamicImage {
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(resolution, resolution, Rgba([r, g, b, a])))
}

fn checker_grayscale(resolution: u32) -> DynamicImage {
    let mut img: GrayImage = ImageBuffer::new(resolution, resolution);
    for (x, y, p) in img.enumerate_pixels_mut() {
        *p = Luma([if (x + y) % 2 == 0 { 0 } else { 255 }]);
    }
    DynamicImage::ImageLuma8(img)
}

#[test]
fn typed_image_settings_builder_returns_the_complete_contract() {
    let settings = terrain_image_import_settings(
        513,
        256.0,
        [-10.0, 90.0],
        HeightmapFormat::R32Float,
        [-10.0, 90.0],
        [2, 3],
        vec!["splat.png".to_string()],
        "holes.png".to_string(),
        200,
        "detail.png".to_string(),
        2,
    )
    .unwrap();

    assert_eq!(settings.tile_coordinates, [2, 3]);
    assert_eq!(settings.format, HeightmapFormat::R32Float);
    assert_eq!(settings.splatmaps, ["splat.png"]);
}

#[test]
fn typed_image_settings_builder_validates_the_complete_contract() {
    let error = terrain_image_import_settings(
        513,
        256.0,
        [0.0, 1.0],
        HeightmapFormat::R16Unorm,
        [0.0, 1.0],
        [0, 0],
        Vec::new(),
        String::new(),
        127,
        String::new(),
        0,
    )
    .unwrap_err();

    assert_eq!(error, TerrainImageSettingsError::SplitZero);
}

#[test]
fn import_settings_limits_match_the_runtime_loader() {
    assert_eq!(acacia_import_support::terrain_settings::MAX_RESOLUTION, MAX_RESOLUTION);
    assert_eq!(acacia_import_support::terrain_settings::MAX_GRID_AXIS, MAX_GRID_AXIS);
}

#[test]
fn import_settings_resolution_grid_matches_the_runtime_loader() {
    for resolution in 2..=MAX_RESOLUTION {
        let rejected = terrain_image_import_settings(
            resolution,
            256.0,
            [0.0, 1.0],
            HeightmapFormat::R16Unorm,
            [0.0, 1.0],
            [0, 0],
            Vec::new(),
            String::new(),
            127,
            String::new(),
            1,
        )
        .err()
            == Some(TerrainImageSettingsError::ResolutionNotPowerOfTwoPlusOne);
        assert_eq!(
            rejected,
            !is_power_of_two_plus_one_resolution(resolution),
            "resolution {resolution}"
        );
    }
}

#[test]
fn encode_heightmap_8bit_promotes_to_16bit_r16unorm() {
    let img = solid_grayscale(128, 4);
    let bytes = encode_heightmap_image(&img, 4, HeightmapFormat::R16Unorm).unwrap();
    assert_eq!(bytes.len(), 4 * 4 * 2);
    // 8-bit value 128 promotes to 128*257 = 32_896 = 0x8080.
    for chunk in bytes.as_chunks::<2>().0 {
        let v = u16::from_le_bytes([chunk[0], chunk[1]]);
        assert_eq!(v, 128 * 257);
    }
}

#[test]
fn encode_heightmap_16bit_passes_through_r16unorm() {
    let img = solid_grayscale16(0xBEEF, 4);
    let bytes = encode_heightmap_image(&img, 4, HeightmapFormat::R16Unorm).unwrap();
    for chunk in bytes.as_chunks::<2>().0 {
        let v = u16::from_le_bytes([chunk[0], chunk[1]]);
        assert_eq!(v, 0xBEEF);
    }
}

#[test]
fn encode_heightmap_r32float_writes_absolute_source_values() {
    let img = solid_grayscale16(0xBEEF, 4);
    let bytes = encode_heightmap_image(&img, 4, HeightmapFormat::R32Float).unwrap();
    assert_eq!(bytes.len(), 4 * 4 * 4);
    for chunk in bytes.as_chunks::<4>().0 {
        let v = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        assert!((v - 0xBEEF as f32).abs() < 1e-3, "expected 0xBEEF got {v}");
    }
}

#[test]
fn encode_heightmap_r32float_maps_normalized_source_to_absolute_range() {
    let img = solid_grayscale16(0xFFFF, 4);
    let bytes = encode_heightmap_image_with_r32_range(&img, 4, HeightmapFormat::R32Float, Some((-10.0, 90.0))).unwrap();
    for chunk in bytes.as_chunks::<4>().0 {
        let v = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        assert!((v - 90.0).abs() < 1e-5, "expected 90.0 got {v}");
    }
}

#[test]
fn encode_heightmap_rejects_resolution_mismatch() {
    let img = solid_grayscale(0, 4);
    let err = encode_heightmap_image(&img, 5, HeightmapFormat::R16Unorm).unwrap_err();
    match err {
        ImportError::ResolutionMismatch { actual, expected, .. } => {
            assert_eq!(actual, 4);
            assert_eq!(expected, 5);
        }
        _ => panic!("wrong error: {err}"),
    }
}

#[test]
fn encode_splatmap_round_trips_rgba() {
    let img = solid_rgba(10, 20, 30, 40, 4);
    let bytes = encode_splatmap_image(&img, 4).unwrap();
    assert_eq!(bytes.len(), 4 * 4 * 4);
    // Verify first pixel.
    assert_eq!(&bytes[0..4], &[10, 20, 30, 40]);
}

#[test]
fn encode_hole_mask_threshold_splits_at_127() {
    let img = checker_grayscale(4);
    let mask = encode_hole_mask_image(&img, 4, 127).unwrap();
    assert_eq!(mask.resolution(), 4);
    // Checker: (x+y) % 2 == 0 -> value 0 (not hole), else value 255 (hole).
    assert!(!mask.is_hole(0, 0).unwrap()); // value 0
    assert!(mask.is_hole(1, 0).unwrap()); // value 255
    assert!(mask.is_hole(0, 1).unwrap()); // value 255
    assert!(!mask.is_hole(1, 1).unwrap()); // value 0
}

#[test]
fn encode_hole_mask_custom_threshold() {
    // With threshold = 200, the value 128 should NOT be a hole.
    let img = solid_grayscale(128, 4);
    let mask = encode_hole_mask_image(&img, 4, 200).unwrap();
    for y in 0..4 {
        for x in 0..4 {
            assert!(
                !mask.is_hole(x, y).unwrap(),
                "({x}, {y}) should not be a hole at threshold 200"
            );
        }
    }
}

#[test]
fn import_tile_minimal_path_decodes_back() {
    // Build a minimal tile (heightmap only) and verify it
    // round-trips through the runtime decoder.
    let resolution = 9;
    let input = TileImportInput {
        coord: UVec2::new(0, 0),
        resolution,
        heightmap_format: HeightmapFormat::R16Unorm,
        height_range: (0.0, 1.0),
        tile_world_size: 1.0,
        r32_height_range: None,
        heightmap: solid_grayscale16(0x1234, resolution),
        splatmaps: Vec::new(),
        hole_mask: None,
        hole_threshold: 127,
        detail_density: None,
    };
    let bytes = import_tile(input).unwrap();
    let tile_data = acacia_terrain::tile_loader::payload::decode_tile(&bytes).unwrap();
    use acacia_terrain::engine::terrain3d as terrain_engine;
    assert_eq!(terrain_engine::terrain_tile_data_heightmap(&tile_data).len(), 9 * 9 * 2);
    assert_eq!(terrain_engine::terrain_tile_data_splatmaps(&tile_data).len(), 0);
    assert_eq!(terrain_engine::terrain_tile_data_coord(&tile_data), UVec2::new(0, 0));
    assert_eq!(terrain_engine::terrain_tile_data_hole_mask(&tile_data).resolution(), 9);
    assert_eq!(terrain_engine::terrain_tile_data_heightmap_mips(&tile_data).len(), 3);
    assert_eq!(
        terrain_engine::terrain_tile_data_normal_map(&tile_data).len(),
        9 * 9 * 4
    );
}

#[test]
fn import_tile_with_splatmap_and_hole_mask() {
    let resolution = 5;
    let splatmap: RgbaImage = ImageBuffer::from_fn(resolution, resolution, |x, y| {
        // Each pixel a different color so the round-trip is
        // detectable.
        Rgba([(x * 8) as u8, (y * 8) as u8, 0, 255])
    });
    let input = TileImportInput {
        coord: UVec2::new(3, 7),
        resolution,
        heightmap_format: HeightmapFormat::R16Unorm,
        height_range: (0.0, 1.0),
        tile_world_size: 1.0,
        r32_height_range: None,
        heightmap: solid_grayscale16(0xABCD, resolution),
        splatmaps: vec![DynamicImage::ImageRgba8(splatmap)],
        hole_mask: Some(solid_grayscale(255, resolution)),
        hole_threshold: 127,
        detail_density: None,
    };
    let bytes = import_tile(input).unwrap();
    let tile_data = acacia_terrain::tile_loader::payload::decode_tile(&bytes).unwrap();
    use acacia_terrain::engine::terrain3d as terrain_engine;
    assert_eq!(terrain_engine::terrain_tile_data_coord(&tile_data), UVec2::new(3, 7));
    assert_eq!(terrain_engine::terrain_tile_data_splatmaps(&tile_data).len(), 1);
    // All bits of hole_mask should be 1 since threshold=127 and
    // every input pixel is 255.
    for y in 0..resolution {
        for x in 0..resolution {
            assert!(
                terrain_engine::terrain_tile_data_hole_mask(&tile_data)
                    .is_hole(x, y)
                    .unwrap()
            );
        }
    }
}

#[test]
fn import_tile_rejects_too_small_resolution() {
    let input = TileImportInput {
        coord: UVec2::ZERO,
        resolution: 0,
        heightmap_format: HeightmapFormat::R16Unorm,
        height_range: (0.0, 1.0),
        tile_world_size: 1.0,
        r32_height_range: None,
        heightmap: solid_grayscale(0, 1),
        splatmaps: Vec::new(),
        hole_mask: None,
        hole_threshold: 127,
        detail_density: None,
    };
    assert!(matches!(
        import_tile(input).unwrap_err(),
        ImportError::ResolutionTooSmall(0)
    ));
}

#[test]
fn import_tile_rejects_too_large_resolution() {
    // We can't easily build an 8193-pixel image without a lot
    // of allocation; verify the early-return short-circuits.
    let resolution = MAX_RESOLUTION + 1;
    let input = TileImportInput {
        coord: UVec2::ZERO,
        resolution,
        heightmap_format: HeightmapFormat::R16Unorm,
        height_range: (0.0, 1.0),
        tile_world_size: 1.0,
        r32_height_range: None,
        heightmap: solid_grayscale(0, 1), // mismatched but never reached
        splatmaps: Vec::new(),
        hole_mask: None,
        hole_threshold: 127,
        detail_density: None,
    };
    assert!(matches!(
        import_tile(input).unwrap_err(),
        ImportError::ResolutionTooLarge(_)
    ));
}

#[test]
fn import_tile_rejects_non_power_of_two_plus_one_resolution() {
    let resolution = 8;
    let input = TileImportInput {
        coord: UVec2::ZERO,
        resolution,
        heightmap_format: HeightmapFormat::R16Unorm,
        height_range: (0.0, 1.0),
        tile_world_size: 1.0,
        r32_height_range: None,
        heightmap: solid_grayscale(0, resolution),
        splatmaps: Vec::new(),
        hole_mask: None,
        hole_threshold: 127,
        detail_density: None,
    };
    assert!(matches!(
        import_tile(input).unwrap_err(),
        ImportError::ResolutionNotPowerOfTwoPlusOne(8)
    ));
}

#[test]
fn split_master_image_produces_n_squared_tiles() {
    // 4x4 split of a 5x5 master at tile_resolution=2: each
    // tile is 2x2, master = 1 + 4*(2-1) = 5 pixels per side.
    let master_size = 5;
    let mut master = image::GrayImage::new(master_size, master_size);
    for (x, y, p) in master.enumerate_pixels_mut() {
        *p = Luma([(y * master_size + x) as u8]);
    }
    let master = DynamicImage::ImageLuma8(master);
    let tiles = split_master_image(&master, 4, 2).unwrap();
    assert_eq!(tiles.len(), 16);
    // First tile = (0, 0); its top-left pixel = master(0, 0) = 0.
    let tile_00 = tiles[0].to_luma8();
    assert_eq!(tile_00.get_pixel(0, 0)[0], 0);
    // Tile (1, 0) starts at master x=1; its top-left = master(1, 0) = 1.
    let tile_10 = tiles[1].to_luma8();
    assert_eq!(tile_10.get_pixel(0, 0)[0], 1);
    // Adjacent tiles (0, 0) and (1, 0) share the column at master x=1:
    // tile_00.get_pixel(1, 0) == tile_10.get_pixel(0, 0).
    assert_eq!(tile_00.get_pixel(1, 0), tile_10.get_pixel(0, 0));
}

#[test]
fn split_master_image_rejects_size_mismatch() {
    // 5x5 master but split=2 + tile_resolution=5 expects
    // 1 + 2*(5-1) = 9 pixels per side; mismatch.
    let img = solid_grayscale(0, 5);
    let err = split_master_image(&img, 2, 5).unwrap_err();
    assert!(matches!(err, ImportError::SplitDimensionMismatch { expected: 9, .. }));
}

#[test]
fn split_master_image_rejects_zero_split() {
    let img = solid_grayscale(0, 5);
    let err = split_master_image(&img, 0, 4).unwrap_err();
    assert!(matches!(err, ImportError::SplitZero));
}

#[test]
fn import_tile_rejects_more_than_four_splatmaps() {
    let resolution = 5;
    let splat_img = solid_rgba(0, 0, 0, 255, resolution);
    let input = TileImportInput {
        coord: UVec2::ZERO,
        resolution,
        heightmap_format: HeightmapFormat::R16Unorm,
        height_range: (0.0, 1.0),
        tile_world_size: 1.0,
        r32_height_range: None,
        heightmap: solid_grayscale16(0, resolution),
        splatmaps: vec![
            splat_img.clone(),
            splat_img.clone(),
            splat_img.clone(),
            splat_img.clone(),
            splat_img.clone(),
        ],
        hole_mask: None,
        hole_threshold: 127,
        detail_density: None,
    };
    match import_tile(input).unwrap_err() {
        ImportError::TooManySplatmaps { index } => assert_eq!(index, 4),
        other => panic!("wrong error: {other}"),
    }
}

#[test]
fn resolve_r32_height_range_returns_none_when_neither_set() {
    assert_eq!(resolve_r32_height_range(None, None).unwrap(), None);
}

#[test]
fn resolve_r32_height_range_returns_pair_when_both_set() {
    assert_eq!(
        resolve_r32_height_range(Some(-10.0), Some(90.0)).unwrap(),
        Some((-10.0, 90.0))
    );
}

#[test]
fn resolve_r32_height_range_rejects_only_min_set() {
    match resolve_r32_height_range(Some(-10.0), None).unwrap_err() {
        ImportError::InvalidR32HeightRange { min, max } => {
            assert_eq!(min, -10.0);
            assert!(max.is_nan());
        }
        other => panic!("wrong error: {other}"),
    }
}

#[test]
fn resolve_r32_height_range_rejects_only_max_set() {
    match resolve_r32_height_range(None, Some(90.0)).unwrap_err() {
        ImportError::InvalidR32HeightRange { min, max } => {
            assert!(min.is_nan());
            assert_eq!(max, 90.0);
        }
        other => panic!("wrong error: {other}"),
    }
}

#[test]
fn resolve_r32_height_range_rejects_max_less_than_min_even_when_both_set() {
    assert!(matches!(
        resolve_r32_height_range(Some(90.0), Some(-10.0)).unwrap_err(),
        ImportError::InvalidR32HeightRange { .. }
    ));
}

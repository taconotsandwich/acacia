use super::*;
use acacia_core::HeightmapFormat;

fn settings(resolution: u32, split: u32) -> TerrainImageSettings {
    TerrainImageSettings {
        resolution,
        tile_world_size: 256.0,
        height_range: [0.0, 1.0],
        format: HeightmapFormat::R16Unorm,
        r32_height_range: [0.0, 1.0],
        tile_coordinates: [0, 0],
        splatmaps: Vec::new(),
        holes: String::new(),
        hole_threshold: 127,
        detail_density: String::new(),
        split,
    }
}

#[test]
fn largest_power_of_two_plus_one_under_the_runtime_cap_is_valid() {
    validate_terrain_image_settings(&settings(4_097, 1)).unwrap();
}

#[test]
fn maximum_grid_axis_split_is_valid_for_two_vertex_tiles() {
    validate_terrain_image_settings(&settings(2, MAX_GRID_AXIS)).unwrap();
}

#[test]
fn resolution_above_the_cap_or_off_power_of_two_plus_one_is_rejected() {
    assert_eq!(
        validate_terrain_image_settings(&settings(MAX_RESOLUTION + 1, 1)),
        Err(TerrainImageSettingsError::ResolutionTooLarge {
            maximum: MAX_RESOLUTION
        })
    );
    assert_eq!(
        validate_terrain_image_settings(&settings(6, 1)),
        Err(TerrainImageSettingsError::ResolutionNotPowerOfTwoPlusOne)
    );
}

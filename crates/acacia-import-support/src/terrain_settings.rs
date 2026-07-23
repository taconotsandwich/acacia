use serde::Deserialize;
use thiserror::Error;

pub use acacia_terrain::{MAX_GRID_AXIS, MAX_RESOLUTION};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerrainImageFormat {
    #[serde(rename = "r16unorm")]
    R16Unorm,
    R32Float,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainImageImportSettings {
    pub resolution: u32,
    pub tile_world_size: f32,
    pub height_range: [f32; 2],
    pub format: TerrainImageFormat,
    pub r32_height_range: [f32; 2],
    pub tile_coordinates: [u32; 2],
    pub splatmaps: Vec<String>,
    pub holes: String,
    pub hole_threshold: u8,
    pub detail_density: String,
    pub split: u32,
}

#[derive(Debug, Clone, PartialEq, Error)]
pub enum TerrainImageSettingsError {
    #[error("resolution must be at least 2")]
    ResolutionTooSmall,
    #[error("resolution must not exceed {maximum}")]
    ResolutionTooLarge { maximum: u32 },
    #[error("resolution must be a power of two plus one")]
    ResolutionNotPowerOfTwoPlusOne,
    #[error("tile_world_size must be finite and greater than zero")]
    InvalidTileWorldSize,
    #[error("{field} must be finite with max >= min")]
    InvalidHeightRange { field: &'static str },
    #[error("splatmaps supports at most four images")]
    TooManySplatmaps,
    #[error("splatmaps contains an empty path")]
    EmptySplatmapPath,
    #[error("split must be at least 1")]
    SplitZero,
    #[error("split must not exceed {maximum}")]
    SplitTooLarge { maximum: u32 },
    #[error("split dimensions overflow the image coordinate space")]
    SplitDimensionOverflow,
    #[error("tile_coordinates must be below {maximum} on both axes")]
    TileCoordinatesOutOfRange { maximum: u32 },
    #[error("tile_coordinates plus split exceed the {maximum}-tile grid")]
    SplitTileRangeOutOfRange { maximum: u32 },
}

pub fn validate_terrain_image_settings(
    settings: &TerrainImageImportSettings,
) -> Result<(), TerrainImageSettingsError> {
    if settings.resolution < 2 {
        return Err(TerrainImageSettingsError::ResolutionTooSmall);
    }
    if settings.resolution > MAX_RESOLUTION {
        return Err(TerrainImageSettingsError::ResolutionTooLarge {
            maximum: MAX_RESOLUTION,
        });
    }
    if !acacia_terrain::is_power_of_two_plus_one_resolution(settings.resolution) {
        return Err(TerrainImageSettingsError::ResolutionNotPowerOfTwoPlusOne);
    }
    if !settings.tile_world_size.is_finite() || settings.tile_world_size <= 0.0 {
        return Err(TerrainImageSettingsError::InvalidTileWorldSize);
    }
    validate_range(settings.height_range, "height_range")?;
    validate_range(settings.r32_height_range, "r32_height_range")?;
    if settings.splatmaps.len() > 4 {
        return Err(TerrainImageSettingsError::TooManySplatmaps);
    }
    if settings.splatmaps.iter().any(String::is_empty) {
        return Err(TerrainImageSettingsError::EmptySplatmapPath);
    }
    if settings.split == 0 {
        return Err(TerrainImageSettingsError::SplitZero);
    }
    if settings.split > MAX_GRID_AXIS {
        return Err(TerrainImageSettingsError::SplitTooLarge {
            maximum: MAX_GRID_AXIS,
        });
    }
    let step = settings
        .resolution
        .checked_sub(1)
        .ok_or(TerrainImageSettingsError::SplitDimensionOverflow)?;
    settings
        .split
        .checked_mul(step)
        .and_then(|dimension| dimension.checked_add(1))
        .ok_or(TerrainImageSettingsError::SplitDimensionOverflow)?;
    let tile_count = settings
        .split
        .checked_mul(settings.split)
        .ok_or(TerrainImageSettingsError::SplitDimensionOverflow)?;
    usize::try_from(tile_count).map_err(|_| TerrainImageSettingsError::SplitDimensionOverflow)?;
    if settings
        .tile_coordinates
        .iter()
        .any(|coordinate| *coordinate >= MAX_GRID_AXIS)
    {
        return Err(TerrainImageSettingsError::TileCoordinatesOutOfRange {
            maximum: MAX_GRID_AXIS,
        });
    }
    if settings.tile_coordinates.iter().any(|coordinate| {
        coordinate
            .checked_add(settings.split)
            .is_none_or(|end| end > MAX_GRID_AXIS)
    }) {
        return Err(TerrainImageSettingsError::SplitTileRangeOutOfRange {
            maximum: MAX_GRID_AXIS,
        });
    }
    Ok(())
}

fn validate_range(
    [minimum, maximum]: [f32; 2],
    field: &'static str,
) -> Result<(), TerrainImageSettingsError> {
    if !minimum.is_finite() || !maximum.is_finite() || maximum < minimum {
        return Err(TerrainImageSettingsError::InvalidHeightRange { field });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(resolution: u32, split: u32) -> TerrainImageImportSettings {
        TerrainImageImportSettings {
            resolution,
            tile_world_size: 256.0,
            height_range: [0.0, 1.0],
            format: TerrainImageFormat::R16Unorm,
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
    fn resolution_contract_matches_the_runtime_loader() {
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
}

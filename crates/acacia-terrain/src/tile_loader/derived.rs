use acacia_core::HeightmapFormat;

use crate::MAX_RESOLUTION;
use crate::data::TerrainTileData;

use super::mips::{downsample_heightmap_mip, mip_resolution};
use super::payload::{MAX_MIP_LEVELS, NORMAL_MAP_BYTES_PER_TEXEL, TileBlobError};

/// Number of derived heightmap levels required after the base level.
pub fn required_heightmap_mip_count(base_resolution: u32) -> usize {
    let mut resolution = base_resolution;
    let mut count = 0usize;
    while resolution > 1 {
        resolution = (resolution / 2).max(1);
        count += 1;
    }
    count
}

/// Build the complete required heightmap mip chain.
pub fn build_heightmap_mips(
    base: &[u8],
    base_resolution: u32,
    format: HeightmapFormat,
) -> Result<Vec<Vec<u8>>, TileBlobError> {
    validate_base_heightmap(base, base_resolution, format)?;
    let count = required_heightmap_mip_count(base_resolution);
    Ok((1..=count)
        .map(|level| downsample_heightmap_mip(base, base_resolution, level as u32, format))
        .collect())
}

/// Adjacent-tile heightmaps surrounding a tile when baking seam-continuous
/// border normals. Each present neighbor must share the center tile's
/// resolution, format, and height range.
#[derive(Debug, Clone, Copy, Default)]
pub struct NeighborHeightmaps<'a> {
    /// Heightmap of tile `(tx - 1, ty)`, sampled at `x = resolution - 2`.
    pub left: Option<&'a [u8]>,
    /// Heightmap of tile `(tx + 1, ty)`, sampled at `x = 1`.
    pub right: Option<&'a [u8]>,
    /// Heightmap of tile `(tx, ty - 1)`, sampled at `y = resolution - 2`.
    pub down: Option<&'a [u8]>,
    /// Heightmap of tile `(tx, ty + 1)`, sampled at `y = 1`.
    pub up: Option<&'a [u8]>,
}

/// Bake the world-space normal-map payload using only the tile's own heights.
pub fn bake_normal_map(
    heightmap: &[u8],
    resolution: u32,
    format: HeightmapFormat,
    height_range: (f32, f32),
    tile_world_size: f32,
) -> Result<Vec<u8>, TileBlobError> {
    bake_normal_map_with_neighbors(
        heightmap,
        resolution,
        format,
        height_range,
        tile_world_size,
        NeighborHeightmaps::default(),
    )
}

/// Bake the world-space normal-map payload using adjacent tiles' interior edges
/// at shared borders so neighboring tiles agree on seam normals.
pub fn bake_normal_map_with_neighbors(
    heightmap: &[u8],
    resolution: u32,
    format: HeightmapFormat,
    height_range: (f32, f32),
    tile_world_size: f32,
    neighbors: NeighborHeightmaps<'_>,
) -> Result<Vec<u8>, TileBlobError> {
    validate_base_heightmap(heightmap, resolution, format)?;
    for neighbor in [neighbors.left, neighbors.right, neighbors.down, neighbors.up]
        .into_iter()
        .flatten()
    {
        validate_base_heightmap(neighbor, resolution, format)?;
    }
    if !(tile_world_size.is_finite() && tile_world_size > 0.0) {
        return Err(TileBlobError::InvalidTileWorldSize(tile_world_size));
    }
    if !(height_range.0.is_finite() && height_range.1.is_finite() && height_range.0 < height_range.1) {
        return Err(TileBlobError::InvalidHeightRange {
            min: height_range.0,
            max: height_range.1,
        });
    }

    let spacing = tile_world_size / (resolution - 1) as f32;
    let last = resolution - 1;
    let mut output = Vec::with_capacity((resolution * resolution * 4) as usize);
    for y in 0..resolution {
        for x in 0..resolution {
            let dh_dx = if x == 0
                && let Some(left_hm) = neighbors.left
            {
                let h_left = read_height(left_hm, resolution, last - 1, y, format, height_range)?;
                let h_right = read_height(heightmap, resolution, 1, y, format, height_range)?;
                (h_right - h_left) / (2.0 * spacing)
            } else if x == last
                && let Some(right_hm) = neighbors.right
            {
                let h_left = read_height(heightmap, resolution, last - 1, y, format, height_range)?;
                let h_right = read_height(right_hm, resolution, 1, y, format, height_range)?;
                (h_right - h_left) / (2.0 * spacing)
            } else {
                let left = x.saturating_sub(1);
                let right = (x + 1).min(last);
                let dx_span = (right - left) as f32 * spacing;
                (read_height(heightmap, resolution, right, y, format, height_range)?
                    - read_height(heightmap, resolution, left, y, format, height_range)?)
                    / dx_span
            };

            let dh_dz = if y == 0
                && let Some(down_hm) = neighbors.down
            {
                let h_down = read_height(down_hm, resolution, x, last - 1, format, height_range)?;
                let h_up = read_height(heightmap, resolution, x, 1, format, height_range)?;
                (h_up - h_down) / (2.0 * spacing)
            } else if y == last
                && let Some(up_hm) = neighbors.up
            {
                let h_down = read_height(heightmap, resolution, x, last - 1, format, height_range)?;
                let h_up = read_height(up_hm, resolution, x, 1, format, height_range)?;
                (h_up - h_down) / (2.0 * spacing)
            } else {
                let down = y.saturating_sub(1);
                let up = (y + 1).min(last);
                let dz_span = (up - down) as f32 * spacing;
                (read_height(heightmap, resolution, x, up, format, height_range)?
                    - read_height(heightmap, resolution, x, down, format, height_range)?)
                    / dz_span
            };

            let normal = glam::Vec3::new(-dh_dx, 1.0, -dh_dz).normalize();
            output.extend_from_slice(&[
                encode_normal_component(normal.x),
                encode_normal_component(normal.y),
                encode_normal_component(normal.z),
                u8::MAX,
            ]);
        }
    }
    Ok(output)
}

/// Rebuild every payload derived from a tile's base heightmap.
pub fn rebuild_derived_tile_data(
    tile: &mut TerrainTileData,
    format: HeightmapFormat,
    height_range: (f32, f32),
    tile_world_size: f32,
) -> Result<(), TileBlobError> {
    rebuild_derived_tile_data_with_neighbors(
        tile,
        format,
        height_range,
        tile_world_size,
        NeighborHeightmaps::default(),
    )
}

/// Rebuild heightmap mips and border-continuous normal map using optional
/// adjacent-tile heightmaps.
pub fn rebuild_derived_tile_data_with_neighbors(
    tile: &mut TerrainTileData,
    format: HeightmapFormat,
    height_range: (f32, f32),
    tile_world_size: f32,
    neighbors: NeighborHeightmaps<'_>,
) -> Result<(), TileBlobError> {
    let resolution = tile.hole_mask.resolution();
    tile.heightmap_mips = build_heightmap_mips(&tile.heightmap, resolution, format)?;
    tile.normal_map = bake_normal_map_with_neighbors(
        &tile.heightmap,
        resolution,
        format,
        height_range,
        tile_world_size,
        neighbors,
    )?;
    Ok(())
}

pub(crate) fn validate_derived_tile_data(tile: &TerrainTileData, format: HeightmapFormat) -> Result<(), TileBlobError> {
    let resolution = tile.hole_mask.resolution();
    validate_base_heightmap(&tile.heightmap, resolution, format)?;

    let actual_mip_levels = tile.heightmap_mips.len();
    let total_mip_levels = actual_mip_levels.saturating_add(1);
    if total_mip_levels > MAX_MIP_LEVELS {
        return Err(TileBlobError::TooManyMipLevels(total_mip_levels));
    }
    let expected_mips = required_heightmap_mip_count(resolution);
    if actual_mip_levels != expected_mips {
        return Err(TileBlobError::MipLevelCountMismatch {
            expected: expected_mips,
            actual: actual_mip_levels,
        });
    }
    for (index, mip) in tile.heightmap_mips.iter().enumerate() {
        let mip_resolution = mip_resolution(resolution, index as u32 + 1);
        let expected = (mip_resolution as usize)
            .saturating_mul(mip_resolution as usize)
            .saturating_mul(format.bytes_per_texel());
        if mip.len() != expected {
            return Err(TileBlobError::PayloadLengthMismatch {
                label: "heightmap_mip",
                resolution: mip_resolution,
                expected,
                actual: mip.len(),
            });
        }
    }

    let expected_normal = (resolution as usize)
        .saturating_mul(resolution as usize)
        .saturating_mul(NORMAL_MAP_BYTES_PER_TEXEL);
    if tile.normal_map.len() != expected_normal {
        return Err(TileBlobError::PayloadLengthMismatch {
            label: "normal_map",
            resolution,
            expected: expected_normal,
            actual: tile.normal_map.len(),
        });
    }
    Ok(())
}

pub(super) fn validate_base_heightmap(
    heightmap: &[u8],
    resolution: u32,
    format: HeightmapFormat,
) -> Result<(), TileBlobError> {
    if !(2..=MAX_RESOLUTION).contains(&resolution) {
        return Err(TileBlobError::InvalidResolution {
            resolution,
            min: 2,
            max: MAX_RESOLUTION,
        });
    }
    let expected = (resolution as usize)
        .saturating_mul(resolution as usize)
        .saturating_mul(format.bytes_per_texel());
    if heightmap.len() != expected {
        return Err(TileBlobError::PayloadLengthMismatch {
            label: "heightmap",
            resolution,
            expected,
            actual: heightmap.len(),
        });
    }
    if format == HeightmapFormat::R32Float {
        for (index, encoded) in heightmap.as_chunks::<4>().0.iter().enumerate() {
            let value = f32::from_le_bytes([encoded[0], encoded[1], encoded[2], encoded[3]]);
            if !value.is_finite() {
                return Err(TileBlobError::NonFiniteHeight {
                    x: index as u32 % resolution,
                    y: index as u32 / resolution,
                });
            }
        }
    }
    Ok(())
}

fn read_height(
    heightmap: &[u8],
    resolution: u32,
    x: u32,
    y: u32,
    format: HeightmapFormat,
    height_range: (f32, f32),
) -> Result<f32, TileBlobError> {
    let texel = (y * resolution + x) as usize;
    let value = match format {
        HeightmapFormat::R16Unorm => {
            let offset = texel * 2;
            let encoded = u16::from_le_bytes([heightmap[offset], heightmap[offset + 1]]);
            height_range.0 + (encoded as f32 / u16::MAX as f32) * (height_range.1 - height_range.0)
        }
        HeightmapFormat::R32Float => {
            let offset = texel * 4;
            f32::from_le_bytes([
                heightmap[offset],
                heightmap[offset + 1],
                heightmap[offset + 2],
                heightmap[offset + 3],
            ])
        }
    };
    if !value.is_finite() {
        return Err(TileBlobError::NonFiniteHeight { x, y });
    }
    Ok(value)
}

fn encode_normal_component(value: f32) -> u8 {
    ((value.clamp(-1.0, 1.0) * 0.5 + 0.5) * u8::MAX as f32).round() as u8
}

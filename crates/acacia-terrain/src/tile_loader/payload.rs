use acacia_core::{Asset, HeightmapFormat};
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

use crate::MAX_RESOLUTION;
use crate::data::TerrainTileData;
use crate::hole_mask::HoleMask;

#[cfg(any(feature = "authoring", test))]
use super::derived::validate_base_heightmap;
use super::derived::validate_derived_tile_data;

const MAX_SPLATMAPS: usize = 4;

/// Maximum total heightmap mip levels accepted for one tile, including
/// the base level.
pub const MAX_MIP_LEVELS: usize = 16;

/// Bytes per texel in the baked RGBA8 normal map.
pub const NORMAL_MAP_BYTES_PER_TEXEL: usize = 4;

#[derive(Debug, thiserror::Error)]
pub enum TileBlobError {
    #[error("{0}")]
    Deserialize(String),
    #[error(transparent)]
    Encode(#[from] acacia_binary::BinaryError),
    #[error("splatmap count {0} exceeds the 4-splatmap budget")]
    TooManySplatmaps(usize),
    #[error("resolution mismatch: heightmap={heightmap}, other={other}")]
    ResolutionMismatch { heightmap: u32, other: u32 },
    #[error("invalid resolution {resolution}: must be in {min}..={max}")]
    InvalidResolution { resolution: u32, min: u32, max: u32 },
    #[error("splatmap position {position} declares index {index}")]
    SplatmapIndexMismatch { position: usize, index: u32 },
    #[error("{label} payload length {actual} does not match expected {expected} for resolution {resolution}")]
    PayloadLengthMismatch {
        label: &'static str,
        resolution: u32,
        expected: usize,
        actual: usize,
    },
    #[error(
        "heightmap payload length {actual} does not match R16 length {r16} or R32 length {r32} for resolution {resolution}"
    )]
    UnknownHeightmapPayloadLength {
        resolution: u32,
        r16: usize,
        r32: usize,
        actual: usize,
    },
    #[error("heightmap mip count {0} exceeds the {max}-level cap", max = MAX_MIP_LEVELS)]
    TooManyMipLevels(usize),
    #[error("heightmap mip count {actual} does not match required count {expected}")]
    MipLevelCountMismatch { expected: usize, actual: usize },
    #[error("terrain tile world size must be finite and positive, got {0}")]
    InvalidTileWorldSize(f32),
    #[error("terrain height range must be finite and increasing, got [{min}, {max}]")]
    InvalidHeightRange { min: f32, max: f32 },
    #[error("terrain height at ({x}, {y}) is not finite")]
    NonFiniteHeight { x: u32, y: u32 },
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
pub(crate) struct RawTileData {
    coord: glam::UVec2,
    pub(super) heightmap_resolution: u32,
    heightmap: Vec<u8>,
    pub(super) heightmap_mips_resolution: u32,
    pub(super) heightmap_mips: Vec<Vec<u8>>,
    pub(super) splatmaps: Vec<RawSplatmap>,
    pub(super) hole_mask: HoleMask,
    pub(super) detail_density_resolution: u32,
    detail_density: Vec<u8>,
    pub(super) normal_map_resolution: u32,
    normal_map: Vec<u8>,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
pub(super) struct RawSplatmap {
    pub(super) resolution: u32,
    pub(super) index: u32,
    payload: Vec<u8>,
}

impl TryFrom<RawTileData> for TerrainTileData {
    type Error = TileBlobError;

    fn try_from(raw: RawTileData) -> Result<Self, Self::Error> {
        validate_resolution(raw.heightmap_resolution)?;
        let heightmap_format = infer_heightmap_format(raw.heightmap_resolution, raw.heightmap.len())?;

        validate_resolution(raw.heightmap_mips_resolution)?;
        validate_matching_resolution(raw.heightmap_resolution, raw.heightmap_mips_resolution)?;

        if raw.splatmaps.len() > MAX_SPLATMAPS {
            return Err(TileBlobError::TooManySplatmaps(raw.splatmaps.len()));
        }
        let mut splatmaps = Vec::with_capacity(raw.splatmaps.len());
        for (position, splatmap) in raw.splatmaps.into_iter().enumerate() {
            validate_resolution(splatmap.resolution)?;
            validate_matching_resolution(raw.heightmap_resolution, splatmap.resolution)?;
            if splatmap.index != position as u32 {
                return Err(TileBlobError::SplatmapIndexMismatch {
                    position,
                    index: splatmap.index,
                });
            }
            splatmaps.push(splatmap.payload);
        }

        validate_resolution(raw.hole_mask.resolution())?;
        validate_matching_resolution(raw.heightmap_resolution, raw.hole_mask.resolution())?;

        validate_resolution(raw.detail_density_resolution)?;
        validate_matching_resolution(raw.heightmap_resolution, raw.detail_density_resolution)?;

        validate_resolution(raw.normal_map_resolution)?;
        validate_matching_resolution(raw.heightmap_resolution, raw.normal_map_resolution)?;

        let tile = TerrainTileData {
            coord: raw.coord,
            heightmap: raw.heightmap,
            heightmap_mips: raw.heightmap_mips,
            splatmaps,
            hole_mask: raw.hole_mask,
            detail_density: raw.detail_density,
            normal_map: raw.normal_map,
        };
        validate_tile_data(&tile, heightmap_format)?;
        Ok(tile)
    }
}

#[cfg(any(feature = "authoring", test))]
impl From<TerrainTileData> for RawTileData {
    fn from(tile: TerrainTileData) -> Self {
        let resolution = tile.hole_mask.resolution();
        let splatmaps = tile
            .splatmaps
            .into_iter()
            .enumerate()
            .map(|(index, payload)| RawSplatmap {
                resolution,
                index: u32::try_from(index).unwrap_or(u32::MAX),
                payload,
            })
            .collect();
        Self {
            coord: tile.coord,
            heightmap_resolution: resolution,
            heightmap: tile.heightmap,
            heightmap_mips_resolution: resolution,
            heightmap_mips: tile.heightmap_mips,
            splatmaps,
            hole_mask: tile.hole_mask,
            detail_density_resolution: resolution,
            detail_density: tile.detail_density,
            normal_map_resolution: resolution,
            normal_map: tile.normal_map,
        }
    }
}

#[cfg(any(feature = "authoring", test))]
pub fn encode_tile(tile: &TerrainTileData, heightmap_format: HeightmapFormat) -> Result<Vec<u8>, TileBlobError> {
    validate_base_heightmap(&tile.heightmap, tile.hole_mask.resolution(), heightmap_format)?;
    let validated = TerrainTileData::try_from(RawTileData::from(tile.clone()))?;
    Ok(acacia_binary::typed_payload::encode(
        TerrainTileData::TYPE_NAME,
        &validated,
    )?)
}

pub fn decode_tile(bytes: &[u8]) -> Result<TerrainTileData, TileBlobError> {
    acacia_binary::typed_payload::decode(TerrainTileData::TYPE_NAME, bytes)
        .map_err(|error| TileBlobError::Deserialize(error.to_string()))
}

fn validate_tile_data(tile: &TerrainTileData, heightmap_format: HeightmapFormat) -> Result<(), TileBlobError> {
    let resolution = tile.hole_mask.resolution();
    let expected_splatmap = payload_len(resolution, 4);
    for splatmap in &tile.splatmaps {
        validate_payload_len("splatmap", resolution, expected_splatmap, splatmap.len())?;
    }

    let expected_detail = payload_len(resolution, 1);
    validate_payload_len("detail_density", resolution, expected_detail, tile.detail_density.len())?;
    validate_derived_tile_data(tile, heightmap_format)
}

fn infer_heightmap_format(resolution: u32, actual: usize) -> Result<HeightmapFormat, TileBlobError> {
    let r16 = payload_len(resolution, HeightmapFormat::R16Unorm.bytes_per_texel());
    let r32 = payload_len(resolution, HeightmapFormat::R32Float.bytes_per_texel());
    match actual {
        length if length == r16 => Ok(HeightmapFormat::R16Unorm),
        length if length == r32 => Ok(HeightmapFormat::R32Float),
        _ => Err(TileBlobError::UnknownHeightmapPayloadLength {
            resolution,
            r16,
            r32,
            actual,
        }),
    }
}

fn validate_resolution(resolution: u32) -> Result<(), TileBlobError> {
    if !(2..=MAX_RESOLUTION).contains(&resolution) {
        return Err(TileBlobError::InvalidResolution {
            resolution,
            min: 2,
            max: MAX_RESOLUTION,
        });
    }
    Ok(())
}

fn validate_matching_resolution(heightmap: u32, other: u32) -> Result<(), TileBlobError> {
    if other != heightmap {
        return Err(TileBlobError::ResolutionMismatch { heightmap, other });
    }
    Ok(())
}

fn payload_len(resolution: u32, bytes_per_texel: usize) -> usize {
    resolution as usize * resolution as usize * bytes_per_texel
}

fn validate_payload_len(
    label: &'static str,
    resolution: u32,
    expected: usize,
    actual: usize,
) -> Result<(), TileBlobError> {
    if actual != expected {
        return Err(TileBlobError::PayloadLengthMismatch {
            label,
            resolution,
            expected,
            actual,
        });
    }
    Ok(())
}

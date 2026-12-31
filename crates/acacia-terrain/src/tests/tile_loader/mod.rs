use acacia_core::HeightmapFormat;
use acacia_loader::loader::{AssetLoader, LoadContext};
use glam::UVec2;

use crate::MAX_RESOLUTION;
use crate::data::TerrainTileData;
use crate::hole_mask::HoleMask;

use super::derived::{
    NeighborHeightmaps, bake_normal_map, bake_normal_map_with_neighbors, build_heightmap_mips,
    rebuild_derived_tile_data, rebuild_derived_tile_data_with_neighbors, required_heightmap_mip_count,
};
use super::loader::TerrainTileDataLoader;
use super::mips::{downsample_heightmap_mip, mip_resolution};
use super::payload::{
    MAX_MIP_LEVELS, NORMAL_MAP_BYTES_PER_TEXEL, RawTileData, TileBlobError, decode_tile, encode_tile,
};

include!("common.rs");
include!("core.rs");
include!("properties.rs");
include!("derived.rs");
include!("required_payloads.rs");

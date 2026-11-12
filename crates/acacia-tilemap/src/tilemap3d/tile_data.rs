//! The `TileData3D` baked asset: the cell bounds and the occupied cells of a
//! [`Tilemap3D`](super::Tilemap3D), chunk by chunk.
//!
//! The payload is a typed payload of type `acacia.tilemap.tiledata3d`, the
//! envelope of the 2D [`TileData`](crate::TileData):
//!
//! ```text
//! RawTileData3D {
//!   bounds_min: [i32; 3], bounds_size: [i32; 3],
//!   chunks: [RawChunk3D { key: [i32; 3], cells: [(local: u16, tile: u32, orientation: u8)] }]
//! }
//! ```
//!
//! Chunks are sorted by key and cells by local index, and empty chunks are
//! left out, so equal cells encode to equal bytes. Decoding rejects anything
//! else.

use acacia_binary::typed_payload;
use acacia_core::{Asset, Resource};
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use glam::IVec3;
use serde::{Deserialize, Serialize};

use super::cells::{CHUNK_SIZE, TileCell3D, TileData3D};
use super::orientation::CellOrientation;
use crate::bounds_int::BoundsInt;

const CHUNK_CELLS: u16 = (CHUNK_SIZE * CHUNK_SIZE * CHUNK_SIZE) as u16;

/// A `TileData3D` payload that is not in the canonical form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileData3DDecodeError {
    message: String,
}

impl std::fmt::Display for TileData3DDecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for TileData3DDecodeError {}

fn decode_error(message: impl Into<String>) -> TileData3DDecodeError {
    TileData3DDecodeError {
        message: message.into(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct RawChunk3D {
    key: [i32; 3],
    cells: Vec<(u16, u32, u8)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct RawTileData3D {
    bounds_min: [i32; 3],
    bounds_size: [i32; 3],
    chunks: Vec<RawChunk3D>,
}

#[cfg(any(feature = "authoring", feature = "tilemap3d-authoring", test))]
#[derive(Serialize, Deserialize)]
struct TileData3DSource {
    #[serde(rename = "type")]
    type_name: String,
    #[serde(flatten)]
    data: RawTileData3D,
}

impl From<&TileData3D> for RawTileData3D {
    fn from(data: &TileData3D) -> Self {
        let bounds = data.cell_bounds();
        let chunks = data
            .chunk_keys()
            .into_iter()
            .filter_map(|key| {
                let chunk = data.chunk(key)?;
                let cells: Vec<(u16, u32, u8)> = chunk
                    .cells()
                    .iter()
                    .filter_map(|&(local, cell)| {
                        Some((local, cell.tile_id()?, cell.orientation().index()))
                    })
                    .collect();
                (!cells.is_empty()).then(|| RawChunk3D {
                    key: key.to_array(),
                    cells,
                })
            })
            .collect();
        Self {
            bounds_min: bounds.min().to_array(),
            bounds_size: bounds.size().to_array(),
            chunks,
        }
    }
}

/// The cell at `local` in chunk `key`, or `None` when it does not fit `i32`.
fn checked_chunk_cell(key: IVec3, local: u16) -> Option<IVec3> {
    let local = i64::from(local);
    let size = i64::from(CHUNK_SIZE);
    let offset = [local % size, local / size % size, local / (size * size)];
    let axis = |key: i32, offset: i64| i32::try_from(i64::from(key) * size + offset).ok();
    Some(IVec3::new(
        axis(key.x, offset[0])?,
        axis(key.y, offset[1])?,
        axis(key.z, offset[2])?,
    ))
}

impl TryFrom<RawTileData3D> for TileData3D {
    type Error = TileData3DDecodeError;

    fn try_from(raw: RawTileData3D) -> Result<Self, Self::Error> {
        let min = IVec3::from_array(raw.bounds_min);
        let size = IVec3::from_array(raw.bounds_size);
        let bounds = BoundsInt::try_new(min, size).ok_or_else(|| {
            decode_error(format!(
                "cell bounds at {min} with size {size} are not representable"
            ))
        })?;
        let mut data = TileData3D::new();
        data.resize_bounds(bounds);
        let mut previous_key: Option<[i32; 3]> = None;
        for chunk in raw.chunks {
            if previous_key.is_some_and(|previous| previous >= chunk.key) {
                return Err(decode_error(format!(
                    "chunk {:?} is out of order or repeated",
                    chunk.key
                )));
            }
            previous_key = Some(chunk.key);
            if chunk.cells.is_empty() {
                return Err(decode_error(format!("chunk {:?} holds no cell", chunk.key)));
            }
            let key = IVec3::from_array(chunk.key);
            let mut previous_local: Option<u16> = None;
            for (local, tile_id, orientation) in chunk.cells {
                if local >= CHUNK_CELLS {
                    return Err(decode_error(format!(
                        "chunk {key} local index {local} is above {}",
                        CHUNK_CELLS - 1
                    )));
                }
                if previous_local.is_some_and(|previous| previous >= local) {
                    return Err(decode_error(format!(
                        "chunk {key} cell {local} is out of order or repeated"
                    )));
                }
                previous_local = Some(local);
                let orientation = CellOrientation::new(orientation).ok_or_else(|| {
                    decode_error(format!(
                        "chunk {key} cell {local} orientation {orientation} is above {}",
                        CellOrientation::COUNT - 1
                    ))
                })?;
                let cell = checked_chunk_cell(key, local)
                    .filter(|&cell| bounds.contains(cell))
                    .ok_or_else(|| {
                        decode_error(format!(
                            "chunk {key} cell {local} lies outside the cell bounds {bounds}"
                        ))
                    })?;
                data.set_tile(cell, TileCell3D::new(tile_id, orientation))
                    .expect("a cell inside the bounds never grows them");
            }
        }
        Ok(data)
    }
}

impl TileData3D {
    /// Serialize the authored AcaciaData document, not the baked payload.
    #[cfg(any(feature = "authoring", feature = "tilemap3d-authoring", test))]
    pub fn to_source(&self) -> Result<String, TileData3DDecodeError> {
        toml::to_string(&TileData3DSource {
            type_name: Self::TYPE_NAME.to_string(),
            data: RawTileData3D::from(self),
        })
        .map_err(|error| decode_error(error.to_string()))
    }

    /// Parse authored AcaciaData using the same cell validation as runtime.
    #[cfg(any(feature = "authoring", feature = "tilemap3d-authoring", test))]
    pub fn from_source(source: &str) -> Result<Self, TileData3DDecodeError> {
        let source: TileData3DSource =
            toml::from_str(source).map_err(|error| decode_error(error.to_string()))?;
        if source.type_name != Self::TYPE_NAME {
            return Err(decode_error(format!("type must be {}", Self::TYPE_NAME)));
        }
        source.data.try_into()
    }

    /// The canonical typed payload of these cells.
    #[cfg(any(
        feature = "authoring",
        feature = "tilemap3d-authoring",
        feature = "ffi",
        test
    ))]
    pub fn to_bytes(&self) -> Result<Vec<u8>, acacia_binary::BinaryError> {
        typed_payload::encode(Self::TYPE_NAME, &RawTileData3D::from(self))
    }

    /// Decode a canonical typed payload.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, TileData3DDecodeError> {
        let raw: RawTileData3D = typed_payload::decode(Self::TYPE_NAME, bytes)
            .map_err(|error| decode_error(error.to_string()))?;
        raw.try_into()
    }
}

impl Resource for TileData3D {}
impl Asset for TileData3D {
    const TYPE_NAME: &'static str = "acacia.tilemap.tiledata3d";
}

/// Loads baked `TileData3D` payloads imported from typed AcaciaData sources.
pub struct TileData3DLoader;

impl AssetLoader for TileData3DLoader {
    type Asset = TileData3D;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<TileData3D, AssetError> {
        TileData3D::from_bytes(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

/// A chunk key and its cells (index in the chunk, tile id, orientation
/// index), as [`encode_raw`] takes them.
#[cfg(test)]
pub(super) type RawChunkCells3D = ([i32; 3], Vec<(u16, u32, u8)>);

/// Encode a raw payload for tests that build non-canonical bytes.
#[cfg(test)]
pub(super) fn encode_raw(
    bounds_min: [i32; 3],
    bounds_size: [i32; 3],
    chunks: Vec<RawChunkCells3D>,
) -> Vec<u8> {
    let raw = RawTileData3D {
        bounds_min,
        bounds_size,
        chunks: chunks
            .into_iter()
            .map(|(key, cells)| RawChunk3D { key, cells })
            .collect(),
    };
    typed_payload::encode(TileData3D::TYPE_NAME, &raw).unwrap()
}

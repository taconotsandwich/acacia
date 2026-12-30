use acacia_tilemap_editor::brush::TilemapBrushTransform;
use acacia_tilemap_editor::dimension::TilemapDimension;
use acacia_tilemap3d::{CellAxis, CellOrientation};
use serde::Deserialize;

/// Failure decoding 3D tilemap brush transform state.
#[derive(Debug, thiserror::Error)]
pub enum Tilemap3DTransformError {
    #[error("Invalid 3D tilemap brush transform: {0}")]
    InvalidTransformJson(#[source] serde_json::Error),
    #[error("Invalid tilemap brush orientation")]
    InvalidOrientation { orientation: u8 },
    #[error("Invalid tilemap brush floor axis")]
    InvalidFloorAxis { axis: u8 },
}

/// 3D-specific transform state paired with the shared tilemap session brush.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tilemap3DTransform {
    pub orientation: CellOrientation,
    pub floor_axis: CellAxis,
    pub floor_level: i32,
}

impl Default for Tilemap3DTransform {
    fn default() -> Self {
        Self {
            orientation: CellOrientation::IDENTITY,
            floor_axis: CellAxis::PositiveY,
            floor_level: 0,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireTransform {
    orientation: u8,
    floor_axis: u8,
    floor_level: i32,
}

impl TilemapBrushTransform for Tilemap3DTransform {
    const DIMENSION: TilemapDimension = TilemapDimension::D3;
    type Error = Tilemap3DTransformError;

    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "orientation": self.orientation.index(),
            "floorAxis": self.floor_axis as u8,
            "floorLevel": self.floor_level,
        })
    }

    fn from_json(value: serde_json::Value) -> Result<Self, Self::Error> {
        let wire: WireTransform =
            serde_json::from_value(value).map_err(Tilemap3DTransformError::InvalidTransformJson)?;
        Ok(Self {
            orientation: CellOrientation::new(wire.orientation).ok_or(Tilemap3DTransformError::InvalidOrientation {
                orientation: wire.orientation,
            })?,
            floor_axis: *CellAxis::ALL
                .get(usize::from(wire.floor_axis))
                .ok_or(Tilemap3DTransformError::InvalidFloorAxis { axis: wire.floor_axis })?,
            floor_level: wire.floor_level,
        })
    }
}

#[cfg(test)]
#[path = "tests/brush.rs"]
mod tests;

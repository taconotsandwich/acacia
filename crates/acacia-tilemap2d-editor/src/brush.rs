use acacia_tilemap_editor::brush::TilemapBrushTransform;
use acacia_tilemap_editor::dimension::TilemapDimension;
use serde::Deserialize;

/// Failure decoding 2D tilemap brush transform state.
#[derive(Debug, thiserror::Error)]
pub enum Tilemap2DTransformError {
    #[error("Invalid 2D tilemap brush transform: {0}")]
    InvalidTransformJson(#[source] serde_json::Error),
}

/// 2D-specific transform state paired with the shared tilemap session brush.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Tilemap2DTransform {
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
    pub flip_diagonal: bool,
    pub tint: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WireTransform {
    flip_horizontal: bool,
    flip_vertical: bool,
    flip_diagonal: bool,
    tint: u8,
}

impl TilemapBrushTransform for Tilemap2DTransform {
    const DIMENSION: TilemapDimension = TilemapDimension::D2;
    type Error = Tilemap2DTransformError;

    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "flipHorizontal": self.flip_horizontal,
            "flipVertical": self.flip_vertical,
            "flipDiagonal": self.flip_diagonal,
            "tint": self.tint,
        })
    }

    fn from_json(value: serde_json::Value) -> Result<Self, Self::Error> {
        let wire: WireTransform =
            serde_json::from_value(value).map_err(Tilemap2DTransformError::InvalidTransformJson)?;
        Ok(Self {
            flip_horizontal: wire.flip_horizontal,
            flip_vertical: wire.flip_vertical,
            flip_diagonal: wire.flip_diagonal,
            tint: wire.tint,
        })
    }
}

#[cfg(test)]
#[path = "tests/brush.rs"]
mod tests;

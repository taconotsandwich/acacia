use std::fmt;

use crate::routes::api;
use acacia_editor_rs::{EditorContext, EditorContextError, EditorEventKind};
use acacia_tilemap::tilemap3d::{CellAxis, CellOrientation};
use serde::Deserialize;

/// Failure reading, updating, or subscribing to the 3D tilemap session brush.
#[derive(Debug)]
pub enum Tilemap3DBrushError {
    InvalidTileId { tile_id: i32 },
    InvalidState(serde_json::Error),
    InvalidMode { mode: u8 },
    InvalidStateTileId { tile_id: i32 },
    InvalidOrientation { orientation: u8 },
    InvalidFloorAxis { axis: u8 },
    EditorContext(EditorContextError),
}

impl fmt::Display for Tilemap3DBrushError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidTileId { .. } => write!(f, "Tile ids must be nonnegative or -1"),
            Self::InvalidState(source) => write!(f, "Invalid tilemap brush state: {source}"),
            Self::InvalidMode { .. } => write!(f, "Invalid tilemap brush mode"),
            Self::InvalidStateTileId { .. } => write!(f, "Invalid tilemap brush tile id"),
            Self::InvalidOrientation { .. } => write!(f, "Invalid tilemap brush orientation"),
            Self::InvalidFloorAxis { .. } => write!(f, "Invalid tilemap brush floor axis"),
            Self::EditorContext(source) => write!(f, "{source}"),
        }
    }
}

impl std::error::Error for Tilemap3DBrushError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidState(source) => Some(source),
            Self::EditorContext(source) => Some(source),
            Self::InvalidTileId { .. }
            | Self::InvalidMode { .. }
            | Self::InvalidStateTileId { .. }
            | Self::InvalidOrientation { .. }
            | Self::InvalidFloorAxis { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Tilemap3DPaintMode {
    Paint,
    Erase,
    Pick,
    BoxFill,
    BoxErase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tilemap3DBrushState {
    pub tile_id: i32,
    pub orientation: CellOrientation,
    pub mode: Tilemap3DPaintMode,
    pub floor_axis: CellAxis,
    pub floor_level: i32,
}

/// The session brush used by the engine's paint tool and palette.
#[derive(Clone)]
pub struct Tilemap3DBrush {
    context: EditorContext,
}

impl Tilemap3DBrush {
    pub fn current() -> Result<Self, Tilemap3DBrushError> {
        Ok(Self {
            context: EditorContext::current().map_err(Tilemap3DBrushError::EditorContext)?,
        })
    }
    pub fn state(&self) -> Result<Tilemap3DBrushState, Tilemap3DBrushError> {
        decode(
            self.context
                .invoke(api::EDITOR_SESSION_TILEMAP3D_BRUSH_GET_STATE, serde_json::json!({}))
                .map_err(Tilemap3DBrushError::EditorContext)?,
        )
    }
    pub fn set(&self, state: Tilemap3DBrushState) -> Result<Tilemap3DBrushState, Tilemap3DBrushError> {
        if state.tile_id < -1 {
            return Err(Tilemap3DBrushError::InvalidTileId { tile_id: state.tile_id });
        }
        decode(
            self.context
                .invoke(
                    api::EDITOR_SESSION_TILEMAP3D_BRUSH_SET_STATE,
                    serde_json::json!({"state": {
                        "tileId": state.tile_id, "orientation": state.orientation.index(), "mode": state.mode as u8,
                        "floorAxis": state.floor_axis as u8, "floorLevel": state.floor_level,
                    }}),
                )
                .map_err(Tilemap3DBrushError::EditorContext)?,
        )
    }
    pub fn subscribe_changed(&self, handler: impl Fn() + 'static) -> Result<u64, Tilemap3DBrushError> {
        self.context
            .subscribe(EditorEventKind::Tilemap3DBrushChanged, move |_| handler())
            .map_err(Tilemap3DBrushError::EditorContext)
    }
    pub fn unsubscribe_changed(&self, subscription: u64) {
        self.context.events.unsubscribe(subscription);
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    tile_id: i32,
    orientation: u8,
    mode: u8,
    floor_axis: u8,
    floor_level: i32,
}

fn decode(value: serde_json::Value) -> Result<Tilemap3DBrushState, Tilemap3DBrushError> {
    let state: State = serde_json::from_value(value).map_err(Tilemap3DBrushError::InvalidState)?;
    let mode = match state.mode {
        0 => Tilemap3DPaintMode::Paint,
        1 => Tilemap3DPaintMode::Erase,
        2 => Tilemap3DPaintMode::Pick,
        3 => Tilemap3DPaintMode::BoxFill,
        4 => Tilemap3DPaintMode::BoxErase,
        other => return Err(Tilemap3DBrushError::InvalidMode { mode: other }),
    };
    if state.tile_id < -1 {
        return Err(Tilemap3DBrushError::InvalidStateTileId { tile_id: state.tile_id });
    }
    Ok(Tilemap3DBrushState {
        tile_id: state.tile_id,
        orientation: CellOrientation::new(state.orientation).ok_or(Tilemap3DBrushError::InvalidOrientation {
            orientation: state.orientation,
        })?,
        mode,
        floor_axis: *CellAxis::ALL
            .get(usize::from(state.floor_axis))
            .ok_or(Tilemap3DBrushError::InvalidFloorAxis { axis: state.floor_axis })?,
        floor_level: state.floor_level,
    })
}

#[cfg(test)]
#[path = "tests/brush.rs"]
mod tests;

use crate::routes::api;
use acacia_editor_rs::{EditorContext, EditorContextError, EditorEventKind};
use acacia_tilemap::tilemap3d::{CellAxis, CellOrientation};
use serde::Deserialize;

/// Failure reading, updating, or subscribing to the 3D tilemap session brush.
#[derive(Debug, thiserror::Error)]
pub enum Tilemap3DBrushError {
    #[error("Tile ids must be nonnegative or -1")]
    InvalidTileId { tile_id: i32 },
    #[error("Invalid tilemap brush state: {0}")]
    InvalidState(#[source] serde_json::Error),
    #[error("Invalid tilemap brush mode")]
    InvalidMode { mode: u8 },
    #[error("Invalid tilemap brush tile id")]
    InvalidStateTileId { tile_id: i32 },
    #[error("Invalid tilemap brush orientation")]
    InvalidOrientation { orientation: u8 },
    #[error("Invalid tilemap brush floor axis")]
    InvalidFloorAxis { axis: u8 },
    #[error("{0}")]
    EditorContext(#[source] EditorContextError),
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

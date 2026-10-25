use crate::{EditorContext, EditorEventKind};
use acacia_editor_protocol::routes::api;
pub use acacia_tilemap::tilemap3d::{CellAxis, CellOrientation};
use serde::Deserialize;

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
    pub fn current() -> Result<Self, String> {
        Ok(Self {
            context: EditorContext::current()?,
        })
    }
    pub fn state(&self) -> Result<Tilemap3DBrushState, String> {
        decode(
            self.context
                .invoke(api::TILEMAP3D_BRUSH_GET_STATE, serde_json::json!({}))?,
        )
    }
    pub fn set(&self, state: Tilemap3DBrushState) -> Result<Tilemap3DBrushState, String> {
        if state.tile_id < -1 {
            return Err("Tile ids must be nonnegative or -1".into());
        }
        decode(self.context.invoke(api::TILEMAP3D_BRUSH_SET_STATE, serde_json::json!({"state": {
            "tileId": state.tile_id, "orientation": state.orientation.index(), "mode": state.mode as u8,
            "floorAxis": state.floor_axis as u8, "floorLevel": state.floor_level,
        }}))?)
    }
    pub fn subscribe_changed(&self, handler: impl Fn() + 'static) -> Result<u64, String> {
        self.context.check_active()?;
        self.context
            .events
            .subscribe(EditorEventKind::Tilemap3DBrushChanged, move |_| handler())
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

fn decode(value: serde_json::Value) -> Result<Tilemap3DBrushState, String> {
    let state: State = serde_json::from_value(value)
        .map_err(|error| format!("Invalid tilemap brush state: {error}"))?;
    let mode = match state.mode {
        0 => Tilemap3DPaintMode::Paint,
        1 => Tilemap3DPaintMode::Erase,
        2 => Tilemap3DPaintMode::Pick,
        3 => Tilemap3DPaintMode::BoxFill,
        4 => Tilemap3DPaintMode::BoxErase,
        _ => return Err("Invalid tilemap brush mode".into()),
    };
    if state.tile_id < -1 {
        return Err("Invalid tilemap brush tile id".into());
    }
    Ok(Tilemap3DBrushState {
        tile_id: state.tile_id,
        orientation: CellOrientation::new(state.orientation)
            .ok_or("Invalid tilemap brush orientation")?,
        mode,
        floor_axis: *CellAxis::ALL
            .get(usize::from(state.floor_axis))
            .ok_or("Invalid tilemap brush floor axis")?,
        floor_level: state.floor_level,
    })
}

#[cfg(all(test, feature = "plugin"))]
#[path = "tests/tilemap3d.rs"]
mod tests;

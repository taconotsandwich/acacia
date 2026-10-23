//! Access to the engine's active shape tool. Gesture and undo behavior live
//! in that tool; this facade forwards edits to the same selected points.

use acacia_editor_protocol::routes::api;
pub use acacia_terrain::terrain2d::{ShapePoint, ShapeTangentMode};
use serde::Deserialize;

use crate::{EditorContext, EditorEventKind};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    active: bool,
    selected_points: Vec<usize>,
}

/// A handle to the active engine-shipped terrain shape tool in this editor
/// session. Calls require an editor callback, as other authoring APIs do.
#[derive(Clone)]
pub struct Terrain2DShapeTool {
    context: EditorContext,
}

impl Terrain2DShapeTool {
    pub fn active() -> Result<Option<Self>, String> {
        let tool = Self {
            context: EditorContext::current()?,
        };
        Ok(tool.state()?.active.then_some(tool))
    }

    pub fn selected_points(&self) -> Result<Vec<usize>, String> {
        let state = self.state()?;
        if !state.active {
            return Err("The terrain shape tool is not active".into());
        }
        Ok(state.selected_points)
    }

    /// Change one selected point in one undo step.
    pub fn set_selected_point(&self, index: usize, point: ShapePoint) -> Result<(), String> {
        point.validate().map_err(|error| error.to_string())?;
        self.context
            .invoke(
                api::TERRAIN2D_SHAPE_TOOL_SET_SELECTED_POINT,
                serde_json::json!({"index": index, "point": point}),
            )
            .map(|_| ())
    }

    pub fn subscribe_selection_changed(&self, handler: impl Fn() + 'static) -> Result<u64, String> {
        self.context.check_active()?;
        self.context
            .events
            .subscribe(EditorEventKind::Terrain2DPointSelectionChanged, move |_| {
                handler()
            })
    }

    pub fn unsubscribe_selection_changed(&self, subscription: u64) {
        self.context.events.unsubscribe(subscription);
    }

    fn state(&self) -> Result<State, String> {
        let value = self
            .context
            .invoke(api::TERRAIN2D_SHAPE_TOOL_GET_STATE, serde_json::json!({}))?;
        serde_json::from_value(value)
            .map_err(|error| format!("Invalid terrain tool state: {error}"))
    }
}

#[cfg(all(test, feature = "plugin"))]
#[path = "tests/terrain2d.rs"]
mod tests;

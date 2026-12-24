//! Access to the engine's active shape tool. Gesture and undo behavior live
//! in that tool; this facade forwards edits to the same selected points.

use crate::routes::api;
use acacia_editor_rs::{EditorContext, EditorContextError, EditorEventKind};
use acacia_spline::{Spline2D, SplinePoint2D};
use acacia_terrain::terrain2d::{ShapePointStyle, TerrainError};
use serde::Deserialize;

/// Failure interacting with the active 2D terrain shape tool.
#[derive(Debug, thiserror::Error)]
pub enum Terrain2DShapeToolError {
    #[error("The terrain shape tool is not active")]
    ToolNotActive,
    #[error("{0}")]
    InvalidPoint(#[source] TerrainError),
    #[error("Invalid terrain tool state: {0}")]
    InvalidState(#[source] serde_json::Error),
    #[error("{0}")]
    EditorContext(#[source] EditorContextError),
}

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
    pub fn active() -> Result<Option<Self>, Terrain2DShapeToolError> {
        let tool = Self {
            context: EditorContext::current().map_err(Terrain2DShapeToolError::EditorContext)?,
        };
        Ok(tool.state()?.active.then_some(tool))
    }

    pub fn selected_points(&self) -> Result<Vec<usize>, Terrain2DShapeToolError> {
        let state = self.state()?;
        if !state.active {
            return Err(Terrain2DShapeToolError::ToolNotActive);
        }
        Ok(state.selected_points)
    }

    /// Change one selected point and its style in one undo step; refused when the spline
    /// would refuse the point or the style is invalid.
    pub fn set_selected_point(
        &self,
        index: usize,
        point: SplinePoint2D,
        style: ShapePointStyle,
    ) -> Result<(), Terrain2DShapeToolError> {
        Spline2D::default()
            .with_points(vec![point])
            .map_err(|error| Terrain2DShapeToolError::InvalidPoint(error.into()))?;
        acacia_terrain::engine::terrain2d::validate_shape_point_style(&style)
            .map_err(Terrain2DShapeToolError::InvalidPoint)?;
        self.context
            .invoke(
                api::EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_SET_SELECTED_POINT,
                serde_json::json!({"index": index, "point": point, "style": style}),
            )
            .map(|_| ())
            .map_err(Terrain2DShapeToolError::EditorContext)
    }

    pub fn subscribe_selection_changed(&self, handler: impl Fn() + 'static) -> Result<u64, Terrain2DShapeToolError> {
        self.context
            .subscribe(EditorEventKind::Terrain2DPointSelectionChanged, move |_| handler())
            .map_err(Terrain2DShapeToolError::EditorContext)
    }

    pub fn unsubscribe_selection_changed(&self, subscription: u64) {
        self.context.events.unsubscribe(subscription);
    }

    fn state(&self) -> Result<State, Terrain2DShapeToolError> {
        let value = self
            .context
            .invoke(
                api::EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_GET_STATE,
                serde_json::json!({}),
            )
            .map_err(Terrain2DShapeToolError::EditorContext)?;
        serde_json::from_value(value).map_err(Terrain2DShapeToolError::InvalidState)
    }
}

#[cfg(test)]
#[path = "tests/shape_tool.rs"]
mod tests;

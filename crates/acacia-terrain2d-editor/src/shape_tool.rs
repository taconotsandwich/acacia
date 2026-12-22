//! Access to the engine's active shape tool. Gesture and undo behavior live
//! in that tool; this facade forwards edits to the same selected points.

use std::fmt;

use crate::routes::api;
use acacia_editor_rs::{EditorContext, EditorContextError, EditorEventKind};
use acacia_terrain::terrain2d::{ShapePoint, ShapePointError};
use serde::Deserialize;

/// Failure interacting with the active 2D terrain shape tool.
#[derive(Debug)]
pub enum Terrain2DShapeToolError {
    ToolNotActive,
    InvalidPoint(ShapePointError),
    InvalidState(serde_json::Error),
    EditorContext(EditorContextError),
}

impl fmt::Display for Terrain2DShapeToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ToolNotActive => write!(f, "The terrain shape tool is not active"),
            Self::InvalidPoint(source) => write!(f, "{source}"),
            Self::InvalidState(source) => write!(f, "Invalid terrain tool state: {source}"),
            Self::EditorContext(source) => write!(f, "{source}"),
        }
    }
}

impl std::error::Error for Terrain2DShapeToolError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidPoint(source) => Some(source),
            Self::InvalidState(source) => Some(source),
            Self::EditorContext(source) => Some(source),
            Self::ToolNotActive => None,
        }
    }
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

    /// Change one selected point in one undo step.
    pub fn set_selected_point(&self, index: usize, point: ShapePoint) -> Result<(), Terrain2DShapeToolError> {
        acacia_terrain::engine::terrain2d::validate_shape_point(&point)
            .map_err(Terrain2DShapeToolError::InvalidPoint)?;
        self.context
            .invoke(
                api::EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_SET_SELECTED_POINT,
                serde_json::json!({"index": index, "point": point}),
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

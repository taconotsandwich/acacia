mod build;
mod context;
#[cfg(feature = "plugin")]
mod gizmos;
#[cfg(feature = "plugin")]
pub use acacia_script_rs::editor::{draw_gizmo, GizmoType};
pub use build::{
    BuildConfiguration, BuildOptions, BuildPipeline, BuildProcessor, BuildProfile, BuildProfileId,
    BuildReport, BuildResultKind, BuildTarget,
};
#[cfg(feature = "plugin")]
pub use gizmos::{EditorGizmos, GizmoTarget};
#[cfg(feature = "plugin")]
mod assets;
#[cfg(feature = "plugin")]
pub use assets::{AssetChangeEvent, AssetChangeKind, AssetChanges, AssetId, AssetPostprocessor};
mod tool;
#[cfg(feature = "plugin")]
pub use acacia_script_rs::editor::{asset_postprocessor, build_processor, editor_tool};
pub use context::{EditorContext, EditorEvent, EditorEventKind, EditorEvents};
pub use serde_json::{json, Value};
#[cfg(feature = "plugin")]
pub use tool::{DeclaredEditorTool, EditorTools};
pub use tool::{
    EditorTool, Key, ToolDrawContext, ToolKeyEvent, ToolModifiers, ToolPointerEvent,
    ToolPointerPhase, ToolResponse,
};

pub mod native;

#[cfg(feature = "host")]
mod host;
#[cfg(feature = "host")]
pub use host::{EditorHostCallback, LoadedEditorImage};

#[cfg(feature = "plugin")]
pub fn declarations() -> Result<String, String> {
    if !acacia_script_rs::__private::SCRIPT_RECORD_BUILDERS.is_empty() {
        return Err("An editor image cannot contain game script callbacks".into());
    }
    acacia_script_rs::editor::document::editor_declarations_json()
        .map_err(|error| error.to_string())
}

#[cfg(feature = "plugin")]
mod session;
#[cfg(feature = "plugin")]
pub use session::EditorPluginSession;

#[cfg(feature = "plugin")]
#[doc(hidden)]
pub mod __private {
    pub use crate::assets::run_asset_postprocessor;
    pub use crate::build::{run_postprocessor, run_preprocessor};
    pub use crate::tool::{ToolFactory, EDITOR_TOOL_FACTORIES};
}

#[cfg(all(test, feature = "plugin"))]
extern crate self as acacia_editor_rs;

#[cfg(all(test, feature = "plugin"))]
mod tests;

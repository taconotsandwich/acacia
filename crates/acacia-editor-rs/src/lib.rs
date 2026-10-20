mod context;
pub use context::{EditorContext, EditorEvent, EditorEventKind, EditorEvents};
pub use serde_json::{json, Value};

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

#[cfg(all(test, feature = "plugin"))]
mod tests;

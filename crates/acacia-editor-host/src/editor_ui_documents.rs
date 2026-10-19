//! The UI documents editor code shows in its windows.
//!
//! An editor plugin keeps the HTML and CSS of its windows in the project's
//! editor folders. The project's import compiles them as it compiles every
//! other UI document, a player build leaves them out, and the editor loads
//! them here by the asset id a game document is loaded by.

use std::path::Path;

use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_core::{Asset, AssetId};
use acacia_ui_core::CompiledUiDocument;

/// The compiled UI document `id` names, read from the editor's import of the
/// project at `project_root`.
pub fn load_editor_ui_document(
    project_root: &Path,
    id: AssetId,
) -> Result<CompiledUiDocument, String> {
    let store = ProjectImportStore::open(project_root)
        .map_err(|error| format!("cannot open the project's imports: {error}"))?;
    let entry = store
        .registry()
        .lookup(id)
        .ok_or_else(|| format!("asset {id} is not in the project"))?;
    if entry.type_name() != CompiledUiDocument::TYPE_NAME {
        return Err(format!(
            "'{}' is a {}, not a UI document",
            entry.path(),
            entry.type_name()
        ));
    }
    let bytes = store
        .read_output(&ImportTarget::editor(), id)
        .map_err(|error| format!("cannot read UI document '{}': {error}", entry.path()))?
        .ok_or_else(|| format!("UI document '{}' has not been imported", entry.path()))?;
    CompiledUiDocument::from_bytes(&bytes)
        .map_err(|error| format!("UI document '{}' does not decode: {error}", entry.path()))
}

#[cfg(test)]
#[path = "tests/editor_ui_documents.rs"]
mod tests;

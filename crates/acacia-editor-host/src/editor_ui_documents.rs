//! The UI documents editor code shows in its windows.
//!
//! An editor plugin keeps the HTML and CSS of its windows in the project's
//! editor folders. The project's import compiles them as it compiles every
//! other UI document, a player build leaves them out, and the editor loads
//! them here by the asset id a game document is loaded by.

use std::collections::HashMap;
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

/// A loaded editor UI document and the revision it was loaded at.
pub struct EditorUiDocument {
    pub document: CompiledUiDocument,
    pub revision: u64,
}

/// The editor UI documents the editor has loaded, each with a revision that
/// moves on whenever the import changes or removes it.
///
/// A window that shows a document keeps the revision it loaded and loads the
/// document again once [`EditorUiDocuments::revision`] reports another, the
/// way a game document is mounted again when its asset reloads.
#[derive(Default)]
pub struct EditorUiDocuments {
    revisions: HashMap<AssetId, u64>,
}

impl EditorUiDocuments {
    /// Load the document `id` names, as [`load_editor_ui_document`] does, and
    /// follow its changes from now on. A document that fails to load is
    /// followed too, so a window showing the error learns when to try again.
    pub fn load(&mut self, project_root: &Path, id: AssetId) -> Result<EditorUiDocument, String> {
        let revision = *self.revisions.entry(id).or_default();
        let document = load_editor_ui_document(project_root, id)?;
        Ok(EditorUiDocument { document, revision })
    }

    /// The current revision of a document the editor has loaded.
    pub fn revision(&self, id: AssetId) -> Option<u64> {
        self.revisions.get(&id).copied()
    }

    /// Move on every loaded document the import changed or removed.
    pub fn refresh_imported_assets(&mut self, changed: &[AssetId], removed: &[AssetId]) {
        for id in changed.iter().chain(removed) {
            if let Some(revision) = self.revisions.get_mut(id) {
                *revision += 1;
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/editor_ui_documents.rs"]
mod tests;

//! The UI documents editor code shows in its windows.
//!
//! An editor plugin keeps the HTML and CSS of its windows in the project's
//! editor folders. The project's import compiles them as it compiles every
//! other UI document, a player build leaves them out, and the editor loads
//! them here by the asset id a game document is loaded by.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use acacia_asset::{AssetRegistry, ImportTarget, ProjectImportStore};
use acacia_core::{Asset, AssetId};
use acacia_ui_core::CompiledUiDocument;

/// The compiled UI document `id` names, read from the editor's import of the
/// project at `project_root`.
pub fn load_editor_ui_document(
    project_root: &Path,
    id: AssetId,
) -> Result<CompiledUiDocument, String> {
    read_editor_ui_document(project_root, id).map(|(document, _)| document)
}

/// The document `id` names and the stylesheets it links.
fn read_editor_ui_document(
    project_root: &Path,
    id: AssetId,
) -> Result<(CompiledUiDocument, Vec<AssetId>), String> {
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
    let document = CompiledUiDocument::from_bytes(&bytes)
        .map_err(|error| format!("UI document '{}' does not decode: {error}", entry.path()))?;
    let stylesheets = linked_stylesheets(store.registry(), entry.path(), &document);
    Ok((document, stylesheets))
}

/// The assets of the stylesheets `document` links, each relative `href`
/// resolved from the folder of the document at `document_path`, as the UI
/// runtime resolves it.
fn linked_stylesheets(
    registry: &AssetRegistry,
    document_path: &str,
    document: &CompiledUiDocument,
) -> Vec<AssetId> {
    document
        .stylesheet_links()
        .filter_map(|href| linked_path(document_path, href))
        .filter_map(|path| registry.lookup_by_path(&path).map(|entry| entry.id()))
        .collect()
}

/// The project path the relative `href` names from the document at
/// `document_path`, or `None` for an href with a scheme or a root, or one
/// that climbs out of the project.
fn linked_path(document_path: &str, href: &str) -> Option<String> {
    if href.contains("://") || href.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = document_path.split('/').collect();
    parts.pop();
    for part in href.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// A loaded editor UI document and the revision it was loaded at.
pub struct EditorUiDocument {
    pub document: CompiledUiDocument,
    pub revision: u64,
}

/// The editor UI documents the editor has loaded, each with a revision that
/// moves on whenever the import changes or removes it, or a stylesheet it
/// links.
///
/// A window that shows a document keeps the revision it loaded and loads the
/// document again once [`EditorUiDocuments::revision`] reports another, the
/// way a game document is mounted again when its asset reloads.
#[derive(Default)]
pub struct EditorUiDocuments {
    followed: HashMap<AssetId, FollowedDocument>,
}

#[derive(Default)]
struct FollowedDocument {
    revision: u64,
    /// The stylesheets the document linked when it last loaded, which a
    /// window applies with it.
    stylesheets: Vec<AssetId>,
}

impl EditorUiDocuments {
    /// Load the document `id` names, as [`load_editor_ui_document`] does, and
    /// follow its changes from now on. A document that fails to load is
    /// followed too, so a window showing the error learns when to try again.
    pub fn load(&mut self, project_root: &Path, id: AssetId) -> Result<EditorUiDocument, String> {
        let followed = self.followed.entry(id).or_default();
        let (document, stylesheets) = read_editor_ui_document(project_root, id)?;
        followed.stylesheets = stylesheets;
        Ok(EditorUiDocument {
            document,
            revision: followed.revision,
        })
    }

    /// The current revision of a document the editor has loaded.
    pub fn revision(&self, id: AssetId) -> Option<u64> {
        self.followed.get(&id).map(|followed| followed.revision)
    }

    /// Move on every loaded document the import changed or removed, along
    /// with every one that links a stylesheet the import changed or removed.
    pub fn refresh_imported_assets(&mut self, changed: &[AssetId], removed: &[AssetId]) {
        let touched: HashSet<&AssetId> = changed.iter().chain(removed).collect();
        for (id, followed) in &mut self.followed {
            if touched.contains(id)
                || followed
                    .stylesheets
                    .iter()
                    .any(|stylesheet| touched.contains(stylesheet))
            {
                followed.revision += 1;
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/editor_ui_documents.rs"]
mod tests;

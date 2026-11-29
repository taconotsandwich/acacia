//! Tween documents: the runtime's symbolic clip format, saved verbatim as
//! an ordinary text asset and edited one journaled rewrite at a time.

use acacia_editor::project::{
    AssetDocument, AssetFilesystemOperation, EditorProjectError, OnImportFailure,
    import_project_asset, normalize_asset_stem, open_project_dir_from_state,
    write_project_file_atomically,
};
use acacia_editor::state::EditorState;
use acacia_import::ProjectImportService;
use acacia_tween::TweenClip;
use serde_json::Value;

mod composer;
mod document;
mod inspector;
mod preview;
pub(crate) mod registration;
mod view;
pub use composer::tween_compose;
use document::TweenDocument;
use inspector::{inspector_fields, set_inspector_field};
pub(crate) use preview::{TweenPreviewAsset, selected_tween_preview_asset};
pub(crate) use view::selected_tween_view;

fn invalid(error: impl std::fmt::Display) -> EditorProjectError {
    EditorProjectError::InvalidTweenEdit(error.to_string())
}

/// Save the runtime's symbolic clip format verbatim as an ordinary text asset.
/// Both languages load these bytes through TweenClip::deserialize/Deserialize.
pub fn create_tween_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    name: &str,
) -> Result<String, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(name)?;
    let path = format!("assets/tweens/{stem}.tween.json");
    let file = project_dir.join(&path);
    if file.exists() {
        return Err(EditorProjectError::AssetPathExists(
            file.display().to_string(),
        ));
    }
    let bytes =
        TweenDocument::read(&TweenClip::sequence().serialize().map_err(invalid)?)?.encode()?;
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    write_project_file_atomically(&file, &bytes)?;
    if let Err(error) = import_project_asset(service, state, &path, false) {
        std::fs::remove_file(&file)?;
        return Err(error);
    }
    state.report_info(format!("Created tween {stem}."), "assets");
    Ok(path)
}

pub fn tween_insert_clip(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    parent: usize,
    at: f64,
    clip: &TweenClip,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    edit(service, state, asset_id, "Insert tween clip", |document| {
        document.insert(parent, at, clip).map(|_| ())
    })
}

pub fn tween_remove_clip(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    node: usize,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    edit(service, state, asset_id, "Remove tween clip", |document| {
        document.remove(node)
    })
}

pub fn tween_move_clip(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    node: usize,
    parent: usize,
    at: f64,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    edit(service, state, asset_id, "Move tween clip", |document| {
        document.move_to(node, parent, at)
    })
}

pub fn tween_set_field(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    node: usize,
    field: &str,
    value: Value,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    edit(service, state, asset_id, "Edit tween clip", |document| {
        document.set_field(node, field, value)
    })
}

fn edit(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    label: &str,
    mutate: impl FnOnce(&mut TweenDocument) -> Result<(), EditorProjectError>,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let document = AssetDocument::open(state, asset_id)?;
    edit_document(service, state, document, asset_id, label, mutate)
}

/// Rewrite the tween `source` of `asset_id` with `mutate`. A source that
/// no longer imports is put back and the edit fails.
fn edit_document(
    service: &ProjectImportService,
    state: &mut EditorState,
    source: AssetDocument,
    asset_id: &str,
    label: &str,
    mutate: impl FnOnce(&mut TweenDocument) -> Result<(), EditorProjectError>,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let is_tween = source
        .source_file()
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.ends_with(".tween.json"));
    if !is_tween {
        return Err(EditorProjectError::NotEditableAsset(asset_id.to_string()));
    }
    source.rewrite(
        service,
        state,
        label,
        "tween",
        OnImportFailure::Revert,
        |before| {
            let mut document = TweenDocument::read(before)?;
            let before_value = document.encode()?;
            mutate(&mut document)?;
            let after = document.encode()?;
            // Keep the user's original formatting when the edit changes no values.
            Ok((after != before_value).then_some(after))
        },
    )
}

#[cfg(test)]
#[path = "tests/project/mod.rs"]
mod tests;

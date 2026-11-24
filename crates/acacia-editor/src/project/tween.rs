use acacia_asset::ProjectImportStore;
use acacia_import::ProjectImportService;
use acacia_tween::TweenClip;
use serde_json::Value;

use crate::state::EditorState;

use super::paths::{
    open_project_dir_from_state, parse_asset_id, resolve_asset_source_file,
    source_path_from_registry_path, write_project_file_atomically,
};
use super::{
    AssetFileRewrite, AssetFilesystemOperation, AssetLifecycleScan, EditorProjectError,
    ProjectImportOptions, asset_entries_from_store, begin_journaled_asset_write,
    committed_generation, import_project_asset, import_project_file, normalize_asset_stem,
};

mod composer;
mod document;
mod inspector;
mod preview;
mod view;
pub use composer::tween_compose;
use document::TweenDocument;
pub(super) use inspector::{inspector_fields, set_inspector_field};
pub(crate) use preview::{TweenPreviewAsset, selected_tween_preview_asset};
pub(crate) use view::selected_tween_view;

pub(super) fn invalid(error: impl std::fmt::Display) -> EditorProjectError {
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
    let project_dir = open_project_dir_from_state(state)?;
    let (write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
    let id = parse_asset_id(asset_id)?;
    let entry = write
        .registry()
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let source_path = source_path_from_registry_path(entry.path());
    if !source_path.ends_with(".tween.json") {
        return Err(EditorProjectError::NotEditableAsset(asset_id.to_string()));
    }
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableAsset(asset_id.to_string()))?;
    let before_bytes = std::fs::read(&source_file)?;
    let mut document = TweenDocument::read(&before_bytes)?;
    let before_value = document.encode()?;
    mutate(&mut document)?;
    let after_bytes = document.encode()?;
    let mut operation = AssetFilesystemOperation {
        transaction_id: crate::EditorTransactionId::new(),
        label: label.to_string(),
        project_dir: project_dir.clone(),
        before_generation_sha256: before_generation_sha256.clone(),
        after_generation_sha256: before_generation_sha256,
        moves: Vec::new(),
        rewrites: Vec::new(),
    };
    // Keep the user's original formatting when the edit changes no values.
    if after_bytes == before_value {
        return Ok(operation);
    }
    write_project_file_atomically(&source_file, &after_bytes)?;
    drop(write);
    if let Err(error) = import_project_file(service, &source_file, ProjectImportOptions::new(true))
    {
        write_project_file_atomically(&source_file, &before_bytes)?;
        return Err(error.into());
    }
    let store = ProjectImportStore::open(&project_dir)?;
    operation.after_generation_sha256 = committed_generation(&store)?;
    operation.transaction_id = state.record_asset_filesystem_edit(
        label,
        asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast)?,
    );
    operation.rewrites.push(AssetFileRewrite {
        file: source_file.clone(),
        reimport_file: source_file,
        asset_id: id,
        before_bytes: Some(before_bytes),
        after_bytes,
    });
    state.report_info(format!("{label}."), "tween");
    Ok(operation)
}

#[cfg(test)]
#[path = "../tests/project/tween/mod.rs"]
mod tests;

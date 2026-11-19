use crate::state::EditorState;
use acacia_asset::ProjectImportStore;
use acacia_import::ProjectImportService;

use super::paths::{
    is_css_stylesheet_path, open_project_dir_from_state, parse_asset_id, resolve_asset_source_file,
    source_path_from_registry_path, write_project_file_atomically,
};
use super::{
    AssetFileRewrite, AssetFilesystemOperation, AssetLifecycleScan, EditorProjectError,
    ProjectImportOptions, asset_entries_from_store, begin_journaled_asset_write,
    committed_generation, import_project_file,
};

/// Edit one selector or declaration value in a standalone CSS asset and journal
/// the stylesheet rewrite for undo/redo.
pub fn edit_css_stylesheet_field_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    field: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let (write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
    let id = parse_asset_id(asset_id)?;
    let entry = write
        .registry()
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(entry.path());
    if !is_css_stylesheet_path(&source_path) {
        return Err(EditorProjectError::NotEditableCssStylesheet(
            asset_id.to_string(),
        ));
    }
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableCssStylesheet(asset_id.to_string()))?;

    let before_bytes = std::fs::read(&source_file)?;
    let css = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableCssStylesheet(asset_id.to_string()))?;
    let after_css = crate::ui_document::edit_stylesheet_field(&css, field, value)?;
    let after_bytes = after_css.into_bytes();
    let label = format!("Edit CSS stylesheet {asset_id}.{field}");

    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            transaction_id: crate::EditorTransactionId::new(),
            label,
            project_dir,
            before_generation_sha256: before_generation_sha256.clone(),
            after_generation_sha256: before_generation_sha256,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    drop(write);
    let _ = import_project_file(service, &source_file, ProjectImportOptions::new(true));
    let store = ProjectImportStore::open(&project_dir)?;
    let after_generation_sha256 = committed_generation(&store)?;

    let transaction_id = state.record_asset_filesystem_edit(
        label.clone(),
        asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast)?,
    );
    state.report_info(
        format!("Edited CSS stylesheet {asset_id}.{field}."),
        "assets",
    );

    Ok(AssetFilesystemOperation {
        transaction_id,
        label,
        project_dir,
        before_generation_sha256,
        after_generation_sha256,
        moves: Vec::new(),
        rewrites: vec![AssetFileRewrite {
            file: source_file.clone(),
            reimport_file: source_file,
            asset_id: id,
            before_bytes: Some(before_bytes),
            after_bytes,
        }],
    })
}

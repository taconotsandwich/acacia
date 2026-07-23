use crate::state::EditorState;

use super::paths::{
    is_css_stylesheet_path, open_project_dir_from_state, parse_asset_id, resolve_asset_source_file,
    source_path_from_registry_path, write_project_file_atomically,
};
use super::{
    asset_entries_from_registry, import_project_file, read_asset_registry, AssetFileRewrite,
    AssetFilesystemOperation, AssetLifecycleScan, EditorProjectError, ProjectImportOptions,
};

/// Edit one selector or declaration value in a standalone CSS asset and journal
/// the stylesheet rewrite for undo/redo.
pub fn edit_css_stylesheet_field_journaled(
    state: &mut EditorState,
    asset_id: &str,
    field: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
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
    let registry_toml = registry.to_toml()?;

    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            transaction_id: crate::EditorTransactionId::new(),
            label,
            project_dir,
            before_registry_toml: registry_toml.clone(),
            after_registry_toml: registry_toml,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    let _ = import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));

    let transaction_id = state.record_asset_filesystem_edit(
        label.clone(),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(
        format!("Edited CSS stylesheet {asset_id}.{field}."),
        "assets",
    );

    Ok(AssetFilesystemOperation {
        transaction_id,
        label,
        project_dir,
        before_registry_toml: registry_toml.clone(),
        after_registry_toml: registry_toml,
        moves: Vec::new(),
        rewrites: vec![AssetFileRewrite {
            file: source_file.clone(),
            reimport_file: source_file,
            asset_id: id,
            created: false,
            before_bytes,
            after_bytes,
        }],
    })
}

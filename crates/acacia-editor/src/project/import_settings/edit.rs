use std::collections::BTreeMap;

use acacia_asset::{AssetRegistryError, ImporterSettingValue, ImporterSettings};
use acacia_import::{ImportOptions, ProjectImportService};

use crate::state::EditorState;

use super::super::paths::{
    open_project_dir_from_state, parse_asset_id, resolve_asset_source_file,
    source_path_from_registry_path,
};
use super::super::{
    asset_entries_from_import_transaction, AssetFilesystemOperation, EditorProjectError,
};
use super::binding::resolve_binding;
use super::value::{parse_editor_value, parse_json_pointer, setting_type_at_pointer};

pub(in crate::project) fn set_project_importer_setting_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    setting_pointer: &str,
    raw_value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let id = parse_asset_id(asset_id)?;
    let mut transaction = service.begin()?;
    let before_generation_sha256 = transaction
        .base_generation_sha256()
        .cloned()
        .ok_or_else(|| missing_import_generation(&project_dir))?;
    let catalog = service.catalog_snapshot()?;

    let (source_path, importer_id, current_settings, schema) = {
        let entry = transaction
            .registry()
            .lookup(id)
            .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
        let binding = resolve_binding(&catalog, entry)?
            .ok_or_else(|| EditorProjectError::NotEditableAsset(asset_id.to_string()))?;
        (
            source_path_from_registry_path(entry.path()),
            binding.importer_id.to_owned(),
            binding.settings.clone(),
            binding.schema.clone(),
        )
    };
    schema
        .validate(&current_settings)
        .map_err(AssetRegistryError::from)?;

    let segments = parse_json_pointer(setting_pointer).map_err(|message| {
        EditorProjectError::InvalidImporterSettingValue {
            path: setting_pointer.to_string(),
            message,
        }
    })?;
    let setting_type = setting_type_at_pointer(&schema, setting_pointer).map_err(|_| {
        EditorProjectError::UnknownImporterSetting {
            importer_id: importer_id.clone(),
            path: setting_pointer.to_string(),
        }
    })?;
    let replacement = parse_editor_value(setting_type, raw_value).map_err(|message| {
        EditorProjectError::InvalidImporterSettingValue {
            path: setting_pointer.to_string(),
            message,
        }
    })?;
    let settings = replace_setting(&current_settings, &segments, replacement, setting_pointer)?;
    schema.validate(&settings).map_err(|error| {
        EditorProjectError::InvalidImporterSettingValue {
            path: setting_pointer.to_string(),
            message: error.to_string(),
        }
    })?;

    let label = format!("Edit importer setting {asset_id}{setting_pointer}");
    if settings == current_settings {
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

    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::InvalidAssetPath(source_path.clone()))?;
    let configured_id = transaction.configure_importer_settings(&source_file, settings)?;
    if configured_id != id {
        return Err(AssetRegistryError::Import(format!(
            "importer setting edit for asset '{asset_id}' resolved to '{configured_id}'"
        ))
        .into());
    }
    transaction.import_file_with_options(&source_file, ImportOptions { force: true })?;
    let assets = asset_entries_from_import_transaction(service, &project_dir, &transaction)?;
    let after_generation_sha256 = transaction.commit()?;

    let transaction_id = state.record_asset_filesystem_edit(label.clone(), assets);
    state.report_info(
        format!("Edited importer setting {asset_id}{setting_pointer}."),
        "assets",
    );

    Ok(AssetFilesystemOperation {
        transaction_id,
        label,
        project_dir,
        before_generation_sha256,
        after_generation_sha256,
        moves: Vec::new(),
        rewrites: Vec::new(),
    })
}

fn replace_setting(
    current: &ImporterSettings,
    segments: &[String],
    replacement: ImporterSettingValue,
    setting_pointer: &str,
) -> Result<ImporterSettings, EditorProjectError> {
    let mut values = current.values().clone();
    replace_setting_value(&mut values, segments, replacement).map_err(|message| {
        EditorProjectError::InvalidImporterSettingValue {
            path: setting_pointer.to_string(),
            message,
        }
    })?;
    ImporterSettings::new(values).map_err(|error| EditorProjectError::InvalidImporterSettingValue {
        path: setting_pointer.to_string(),
        message: error.to_string(),
    })
}

fn replace_setting_value(
    values: &mut BTreeMap<String, ImporterSettingValue>,
    segments: &[String],
    replacement: ImporterSettingValue,
) -> Result<(), String> {
    let (segment, rest) = segments
        .split_first()
        .ok_or_else(|| "setting pointer cannot name the root".to_string())?;
    let slot = values
        .get_mut(segment)
        .ok_or_else(|| format!("setting segment '{segment}' does not exist"))?;
    if rest.is_empty() {
        *slot = replacement;
        return Ok(());
    }
    let table = slot
        .as_table_mut()
        .ok_or_else(|| format!("setting segment '{segment}' is not an object"))?;
    replace_setting_value(table, rest, replacement)
}

fn missing_import_generation(project_dir: &std::path::Path) -> EditorProjectError {
    AssetRegistryError::Import(format!(
        "project '{}' has no committed import generation",
        project_dir.display()
    ))
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_replacement_preserves_complete_settings() {
        let current = ImporterSettings::new([
            (
                "texture",
                ImporterSettingValue::Table(BTreeMap::from([
                    ("max_size".to_string(), ImporterSettingValue::Integer(2048)),
                    (
                        "filter".to_string(),
                        ImporterSettingValue::String("linear".to_string()),
                    ),
                ])),
            ),
            ("mipmaps", ImporterSettingValue::Boolean(true)),
        ])
        .unwrap();

        let replaced = replace_setting(
            &current,
            &["texture".to_string(), "max_size".to_string()],
            ImporterSettingValue::Integer(1024),
            "/texture/max_size",
        )
        .unwrap();

        assert_eq!(
            replaced
                .get("texture")
                .and_then(ImporterSettingValue::as_table)
                .and_then(|texture| texture.get("max_size")),
            Some(&ImporterSettingValue::Integer(1024))
        );
        assert_eq!(
            replaced
                .get("texture")
                .and_then(ImporterSettingValue::as_table)
                .and_then(|texture| texture.get("filter"))
                .and_then(ImporterSettingValue::as_str),
            Some("linear")
        );
        assert_eq!(
            replaced.get("mipmaps"),
            Some(&ImporterSettingValue::Boolean(true))
        );
    }
}

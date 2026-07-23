use std::path::Path;

#[cfg(feature = "editor-package-acacia-import-aseprite")]
use acacia_aseprite::AsepriteImportSettings;
use acacia_asset::registry::AssetRegistry;
use acacia_core::AssetId;
#[cfg(feature = "editor-package-acacia-audio")]
use acacia_import::audio_importer::AudioImportSettings;
use acacia_import_support::sprite_settings::SpriteImportSettings;

use crate::import_fields::{ImportFieldDescriptor, ImportKind, ImportSection};
use crate::state::{parse_component_field_value, EditorState};

use super::paths::write_project_file_atomically;
use super::toml_edit_value::toml_value_to_item;
use super::{
    asset_entries_from_registry, import_project_file, AssetFileRewrite, AssetFilesystemOperation,
    AssetLifecycleScan, EditorProjectError, ProjectImportOptions,
};

/// Edit one import-settings field of a sprite/texture or audio asset by writing
/// the explicit value into the `.spriteimport` / `.audioimport` sidecar next to
/// the source (creating the sidecar if absent). The rest of the sidecar
/// (comments, ordering, other keys, `[platform.*]` overrides) is preserved via
/// `toml_edit`. The edited sidecar is validated by deserializing it back through
/// the real `acacia-import` settings struct, then written atomically and
/// snapshotted for undo/redo (a freshly created sidecar is deleted on undo). The
/// source asset is reimported so a running viewport observes the change.
#[allow(clippy::too_many_arguments)]
pub(super) fn set_project_asset_import_field_journaled(
    state: &mut EditorState,
    project_dir: &Path,
    registry: &AssetRegistry,
    id: AssetId,
    asset_id: &str,
    source_file: &Path,
    import_kind: ImportKind,
    descriptors: &[ImportFieldDescriptor],
    field_key: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let descriptor = descriptors
        .iter()
        .find(|descriptor| descriptor.key == field_key)
        .ok_or_else(|| EditorProjectError::UnknownImportField {
            import_kind: import_kind.sidecar_extension().to_string(),
            field: field_key.to_string(),
        })?;

    let sidecar = source_file.with_file_name(format!(
        "{}.{}",
        source_file
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| EditorProjectError::NotEditableAsset(asset_id.to_string()))?,
        import_kind.sidecar_extension(),
    ));

    let existed = sidecar.exists();
    let before_bytes = if existed {
        std::fs::read(&sidecar)?
    } else {
        Vec::new()
    };
    let text = if existed {
        String::from_utf8(before_bytes.clone())
            .map_err(|_| EditorProjectError::NotEditableAsset(asset_id.to_string()))?
    } else {
        initial_import_sidecar_text(import_kind, field_key)?
    };
    let mut document = text.parse::<toml_edit::DocumentMut>().map_err(|err| {
        EditorProjectError::InvalidImportFieldValue {
            field: field_key.to_string(),
            message: format!("existing sidecar is not valid TOML: {err}"),
        }
    })?;

    apply_import_field_edit(&mut document, descriptor, value)?;

    // Validate the whole edited sidecar by round-tripping it through the real
    // `acacia-import` settings struct, so a bad combination is rejected before
    // it ever lands on disk.
    let after_text = document.to_string();
    validate_import_sidecar(import_kind, &sidecar, &after_text, field_key)?;
    let after_bytes = after_text.into_bytes();

    if existed && after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Edit import {asset_id}.{field_key}"),
            project_dir: project_dir.to_path_buf(),
            before_registry_toml: registry.to_toml()?,
            after_registry_toml: registry.to_toml()?,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&sidecar, &after_bytes)?;
    if let Err(import_error) =
        import_project_file(project_dir, source_file, ProjectImportOptions::new(true))
    {
        if existed {
            write_project_file_atomically(&sidecar, &before_bytes)?;
        } else if sidecar.exists() {
            std::fs::remove_file(&sidecar)?;
        }
        return Err(import_error);
    }

    let registry_toml = registry.to_toml()?;
    let transaction_id = state.record_asset_filesystem_edit(
        format!("Edit import {asset_id}.{field_key}"),
        asset_entries_from_registry(project_dir, registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Edited import {asset_id}.{field_key}."), "assets");

    Ok(AssetFilesystemOperation {
        transaction_id,
        label: format!("Edit import {asset_id}.{field_key}"),
        project_dir: project_dir.to_path_buf(),
        before_registry_toml: registry_toml.clone(),
        after_registry_toml: registry_toml,
        moves: Vec::new(),
        rewrites: vec![AssetFileRewrite {
            file: sidecar,
            reimport_file: source_file.to_path_buf(),
            asset_id: id,
            created: !existed,
            before_bytes,
            after_bytes,
        }],
    })
}

fn initial_import_sidecar_text(
    import_kind: ImportKind,
    _field_key: &str,
) -> Result<String, EditorProjectError> {
    match import_kind {
        ImportKind::Sprite | ImportKind::Audio => Ok(String::new()),
        #[cfg(feature = "editor-package-acacia-import-aseprite")]
        ImportKind::Aseprite => {
            toml::to_string(&AsepriteImportSettings::default()).map_err(|err| {
                EditorProjectError::InvalidImportFieldValue {
                    field: _field_key.to_string(),
                    message: err.to_string(),
                }
            })
        }
    }
}

/// Validate `value` against `descriptor` and apply it onto the import-settings
/// `document`, writing into the descriptor's section table (creating the table
/// if absent). An empty value for a string/enum field clears the key, restoring
/// the inherited default.
fn apply_import_field_edit(
    document: &mut toml_edit::DocumentMut,
    descriptor: &ImportFieldDescriptor,
    value: &str,
) -> Result<(), EditorProjectError> {
    use acacia_api_desc::FieldType;

    let key = descriptor.key;
    let trimmed = value.trim();

    // An empty string/enum value clears the key (inherit the importer default).
    let clears_on_empty = matches!(descriptor.ty, FieldType::String | FieldType::Enum { .. });
    if clears_on_empty && trimmed.is_empty() {
        import_section_remove(document, descriptor.section, key);
        return Ok(());
    }

    let parsed =
        parse_component_field_value(&descriptor.ty, value, "import", key).map_err(|err| {
            EditorProjectError::InvalidImportFieldValue {
                field: key.to_string(),
                message: err.to_string(),
            }
        })?;
    let item = toml_value_to_item(&parsed);
    import_section_table_mut(document, descriptor.section)[key] = item;
    Ok(())
}

/// Mutable access to the section table the descriptor writes into, creating it
/// (as an implicit/dotted-free standard table) if it does not yet exist. For the
/// audio root section this is the document's root table.
fn import_section_table_mut(
    document: &mut toml_edit::DocumentMut,
    section: ImportSection,
) -> &mut toml_edit::Table {
    match section.table_key() {
        None => document.as_table_mut(),
        Some(table_key) => {
            if document.get(table_key).is_none() {
                document[table_key] = toml_edit::Item::Table(toml_edit::Table::new());
            }
            document[table_key]
                .as_table_mut()
                .expect("import section is a table")
        }
    }
}

/// Remove `key` from the descriptor's section table if present. Empty sections
/// left behind are harmless (they deserialize back to defaults).
fn import_section_remove(document: &mut toml_edit::DocumentMut, section: ImportSection, key: &str) {
    match section.table_key() {
        None => {
            document.as_table_mut().remove(key);
        }
        Some(table_key) => {
            if let Some(table) = document
                .get_mut(table_key)
                .and_then(|item| item.as_table_mut())
            {
                table.remove(key);
            }
        }
    }
}

/// Reject a sidecar edit whose result no longer deserializes into the real
/// `acacia-import` settings struct (the source of truth for the schema).
fn validate_import_sidecar(
    import_kind: ImportKind,
    _sidecar: &Path,
    text: &str,
    field_key: &str,
) -> Result<(), EditorProjectError> {
    let result: Result<(), String> = match import_kind {
        ImportKind::Sprite => toml::from_str::<SpriteImportSettings>(text)
            .map(|_| ())
            .map_err(|err| err.to_string()),
        #[cfg(feature = "editor-package-acacia-import-aseprite")]
        ImportKind::Aseprite => toml::from_str::<AsepriteImportSettings>(text)
            .map_err(|err| err.to_string())
            .and_then(|settings| settings.validate(_sidecar).map_err(|err| err.to_string())),
        #[cfg(feature = "editor-package-acacia-audio")]
        ImportKind::Audio => toml::from_str::<AudioImportSettings>(text)
            .map(|_| ())
            .map_err(|err| err.to_string()),
        #[cfg(not(feature = "editor-package-acacia-audio"))]
        ImportKind::Audio => {
            Err("audio import settings are not enabled in this editor build".to_string())
        }
    };
    result.map_err(|message| EditorProjectError::InvalidImportFieldValue {
        field: field_key.to_string(),
        message,
    })
}

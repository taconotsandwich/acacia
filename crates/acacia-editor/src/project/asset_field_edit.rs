use std::path::{Path, PathBuf};

use acacia_asset::{ProjectImportStore, ProjectImportWrite};
use acacia_core::AssetId;
use acacia_import::ProjectImportService;

use crate::data_fields::{DataFieldDescriptor, DataTypeSchema};
use crate::material_fields::{MaterialFieldDescriptor, material_fields};
use crate::state::{EditorState, parse_component_field_value};

use super::data_inspector::{implementer_named, short_type_name};
use super::paths::write_project_file_atomically;
use super::toml_edit_value::toml_value_to_item;
use super::{
    AssetFileRewrite, AssetFilesystemOperation, AssetLifecycleScan, EditorProjectError,
    ProjectImportOptions, asset_entries_from_store, committed_generation, import_project_file,
};

/// Read just the `type` header from a `.acaciadata` source file, or `None` if it
/// cannot be read/parsed or carries no header. Used by the asset-edit dispatch to
/// route a data file to the data path without parsing the whole document twice.
pub(super) fn read_data_type_header(source_file: &Path) -> Option<String> {
    let text = std::fs::read_to_string(source_file).ok()?;
    let table: acacia_binary::Table = toml::from_str(&text).ok()?;
    table
        .get("type")
        .and_then(acacia_binary::Value::as_str)
        .map(ToString::to_string)
}

/// Material `.acaciadata` source edit: rewrite one TOML key in place via
/// `toml_edit`, preserving comments, ordering, the `type` header, and untouched
/// keys. The write is atomic and snapshotted for undo/redo; the asset is
/// reimported afterwards.
#[allow(clippy::too_many_arguments)]
pub(super) fn set_project_material_field_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    project_dir: PathBuf,
    write: ProjectImportWrite,
    before_generation_sha256: acacia_asset::Sha256Digest,
    id: AssetId,
    asset_id: &str,
    source_file: PathBuf,
    field_key: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let before_bytes = std::fs::read(&source_file)?;
    let text = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableMaterial(asset_id.to_string()))?;

    let mut document = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|_| EditorProjectError::NotEditableMaterial(asset_id.to_string()))?;
    let material_type = document
        .get("type")
        .and_then(toml_edit::Item::as_str)
        .ok_or_else(|| EditorProjectError::NotEditableMaterial(asset_id.to_string()))?
        .to_string();
    let descriptors = material_fields(&material_type)
        .ok_or_else(|| EditorProjectError::NotEditableMaterial(asset_id.to_string()))?;
    let descriptor = descriptors
        .iter()
        .find(|descriptor| descriptor.key == field_key)
        .ok_or_else(|| EditorProjectError::UnknownMaterialField {
            material_type: material_type.clone(),
            field: field_key.to_string(),
        })?;

    apply_material_field_edit(&mut document, descriptor, value)?;

    let after_text = document.to_string();
    let after_bytes = after_text.into_bytes();
    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Edit material {asset_id}.{field_key}"),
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
        format!("Edit material {asset_id}.{field_key}"),
        asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Edited material {asset_id}.{field_key}."), "assets");

    Ok(AssetFilesystemOperation {
        transaction_id,
        label: format!("Edit material {asset_id}.{field_key}"),
        project_dir,
        before_generation_sha256,
        after_generation_sha256,
        moves: Vec::new(),
        rewrites: vec![AssetFileRewrite {
            file: source_file.clone(),
            reimport_file: source_file,
            asset_id: id,
            before_bytes,
            after_bytes,
        }],
    })
}

/// Data `.acaciadata` source edit: rewrite one TOML key in place via `toml_edit`,
/// preserving comments, ordering, the `type` header, and untouched keys. The edit
/// is validated against the harvested `schema`, the write is atomic and
/// snapshotted for undo/redo, and the asset is reimported afterwards. Mirrors
/// [`set_project_material_field_journaled`] exactly; only the schema source (the
/// build-time [`DataTypeSchema`]) and the error variants differ.
#[allow(clippy::too_many_arguments)]
pub(super) fn set_project_data_field_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    project_dir: PathBuf,
    write: ProjectImportWrite,
    before_generation_sha256: acacia_asset::Sha256Digest,
    id: AssetId,
    asset_id: &str,
    source_file: PathBuf,
    schema: &DataTypeSchema,
    field_key: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let before_bytes = std::fs::read(&source_file)?;
    let text = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableDataAsset(asset_id.to_string()))?;
    let mut document = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|_| EditorProjectError::NotEditableDataAsset(asset_id.to_string()))?;

    let descriptor = schema
        .fields
        .iter()
        .find(|descriptor| descriptor.key == field_key)
        .ok_or_else(|| EditorProjectError::UnknownDataField {
            data_type: schema.name.clone(),
            field: field_key.to_string(),
        })?;

    apply_data_field_edit(&mut document, descriptor, value)?;

    let after_text = document.to_string();
    let after_bytes = after_text.into_bytes();
    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Edit data {asset_id}.{field_key}"),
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
        format!("Edit data {asset_id}.{field_key}"),
        asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Edited data {asset_id}.{field_key}."), "assets");

    Ok(AssetFilesystemOperation {
        transaction_id,
        label: format!("Edit data {asset_id}.{field_key}"),
        project_dir,
        before_generation_sha256,
        after_generation_sha256,
        moves: Vec::new(),
        rewrites: vec![AssetFileRewrite {
            file: source_file.clone(),
            reimport_file: source_file,
            asset_id: id,
            before_bytes,
            after_bytes,
        }],
    })
}

/// Validate `value` against a harvested data `descriptor` and apply it onto
/// `document`. String and `AssetRef` fields clear the key when given an empty
/// value (so a field can be unset — an unset reference must not persist as an
/// empty string, mirroring [`apply_material_field_edit`]); every other
/// scalar/enum is parsed with the shared component value parser and written as
/// TOML. Array fields are read-only in the inspector and never reach this path;
/// if one is targeted anyway it is rejected.
fn apply_data_field_edit(
    document: &mut toml_edit::DocumentMut,
    descriptor: &DataFieldDescriptor,
    value: &str,
) -> Result<(), EditorProjectError> {
    use acacia_api_desc::FieldType;

    let key = descriptor.key.as_str();

    if matches!(descriptor.ty, FieldType::Array { .. }) {
        return Err(EditorProjectError::InvalidDataFieldValue {
            field: key.to_string(),
            message: "array fields are read-only in the data inspector".to_string(),
        });
    }

    if let FieldType::Reference { contract } = &descriptor.ty {
        return apply_data_reference_type(document, key, contract, value);
    }

    // Asset references (and plain strings) clear the key when empty; a non-empty
    // value is stored trimmed.
    if matches!(
        descriptor.ty,
        FieldType::AssetRef { .. } | FieldType::String
    ) {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            document.as_table_mut().remove(key);
        } else {
            document[key] = toml_edit::value(trimmed.to_string());
        }
        return Ok(());
    }

    let parsed =
        parse_component_field_value(&descriptor.ty, value, "data", key).map_err(|err| {
            EditorProjectError::InvalidDataFieldValue {
                field: key.to_string(),
                message: err.to_string(),
            }
        })?;
    document[key] = toml_value_to_item(&parsed);
    Ok(())
}

/// Set the implementation a `[Reference]` field holds from the type picker's
/// `value`: an implementation's type id makes the field a fresh instance of it,
/// a table with only its `type` key, and `0` removes the key, which is null.
/// Picking the implementation the field already holds keeps its values.
fn apply_data_reference_type(
    document: &mut toml_edit::DocumentMut,
    key: &str,
    contract: &acacia_api_desc::ReferenceContract,
    value: &str,
) -> Result<(), EditorProjectError> {
    let invalid = |message: String| EditorProjectError::InvalidDataFieldValue {
        field: key.to_string(),
        message,
    };
    let type_id = value
        .trim()
        .parse::<u64>()
        .map_err(|_| invalid(format!("'{value}' is not a reference type id")))?;
    if type_id == 0 {
        document.as_table_mut().remove(key);
        return Ok(());
    }
    let implementer = contract
        .implementers
        .iter()
        .find(|implementer| implementer.type_id == type_id)
        .ok_or_else(|| {
            invalid(format!(
                "type id {type_id} does not implement '{}'",
                contract.declared_type
            ))
        })?;
    let current = document
        .get(key)
        .and_then(|item| item.get("type"))
        .and_then(toml_edit::Item::as_str)
        .and_then(|name| implementer_named(contract, name));
    if current.is_some_and(|current| current.type_id == type_id) {
        return Ok(());
    }
    let mut table = toml_edit::Table::new();
    table.insert(
        "type",
        toml_edit::value(short_type_name(&implementer.full_name)),
    );
    document[key] = toml_edit::Item::Table(table);
    Ok(())
}

/// Validate `value` against `descriptor` and apply it onto `document`. Texture
/// references and other string fields clear the key when given an empty value;
/// `alpha_mode` is validated against the loader's grammar; every other field is
/// parsed with the shared component value parser and written as TOML.
fn apply_material_field_edit(
    document: &mut toml_edit::DocumentMut,
    descriptor: &MaterialFieldDescriptor,
    value: &str,
) -> Result<(), EditorProjectError> {
    use acacia_api_desc::FieldType;

    let key = descriptor.key;

    // `alpha_mode` is a free-form string with a restricted grammar.
    if key == "alpha_mode" {
        let trimmed = value.trim();
        validate_alpha_mode(trimmed).map_err(|message| {
            EditorProjectError::InvalidMaterialFieldValue {
                field: key.to_string(),
                message,
            }
        })?;
        document[key] = toml_edit::value(trimmed.to_string());
        return Ok(());
    }

    // Texture references (and any other string field) clear the key when empty.
    if matches!(
        descriptor.ty,
        FieldType::AssetRef { .. } | FieldType::String
    ) {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            document.as_table_mut().remove(key);
        } else {
            document[key] = toml_edit::value(trimmed.to_string());
        }
        return Ok(());
    }

    let parsed =
        parse_component_field_value(&descriptor.ty, value, "material", key).map_err(|err| {
            EditorProjectError::InvalidMaterialFieldValue {
                field: key.to_string(),
                message: err.to_string(),
            }
        })?;
    document[key] = toml_value_to_item(&parsed);
    Ok(())
}

/// Mirror of `parse_alpha_mode` in `crates/acacia-material/src/loader.rs`: legal
/// values are `opaque`, `blend`, or `cutoff:<float>` (empty counts as opaque).
fn validate_alpha_mode(value: &str) -> Result<(), String> {
    if value.is_empty() || value == "opaque" || value == "blend" {
        return Ok(());
    }
    if let Some(threshold) = value.strip_prefix("cutoff:") {
        return threshold
            .parse::<f32>()
            .map(|_| ())
            .map_err(|err| format!("invalid cutoff threshold: {err}"));
    }
    Err(format!(
        "expected 'opaque', 'blend', or 'cutoff:<float>', got '{value}'"
    ))
}

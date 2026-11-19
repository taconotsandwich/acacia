use std::path::Path;

use acacia_api_desc::{FieldType, ReferenceContract};
use acacia_import::ProjectImportService;

use crate::data_fields::{DataTypeSchema, builtin_engine_data_schema};
use crate::material_fields::{MaterialFieldDescriptor, material_fields};
use crate::state::{
    ComponentArrayOp, EditorState, default_value_for_type, parse_component_field_value,
    parse_field_path, resolve_leaf_type,
};

use super::asset_document::AssetDocument;
use super::data_inspector::{implementer_named, short_type_name};
use super::data_types::package_editor_of_data_type;
use super::document_edit::{DocumentEditOp, apply_document_edit, array_len, toml_value};
use super::{AssetFilesystemOperation, EditorProjectError, load_data_asset_manifest};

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

/// The schema of the data type `type_header` in the project at `project_dir`:
/// harvested from its scripts, or one of the engine's own.
pub(super) fn data_type_schema(project_dir: &Path, type_header: &str) -> Option<DataTypeSchema> {
    load_data_asset_manifest(project_dir)
        .lookup(type_header)
        .cloned()
        .or_else(|| builtin_engine_data_schema(type_header))
}

/// Why the data asset `asset_id`, of the type `type_header` that has no
/// schema here, takes no field edits: its package's editor authors it, or
/// its schema was never harvested.
pub(super) fn not_editable_data_asset(asset_id: &str, type_header: &str) -> EditorProjectError {
    match package_editor_of_data_type(type_header) {
        Some(editor) => EditorProjectError::PackageEditorDataType {
            data_type: type_header.to_string(),
            editor,
        },
        None => EditorProjectError::NotEditableDataAsset(asset_id.to_string()),
    }
}

/// Material `.acaciadata` source edit: rewrite one TOML key in place,
/// preserving comments, ordering, the `type` header, and untouched keys.
pub(super) fn set_project_material_field_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    document: AssetDocument,
    asset_id: &str,
    field_key: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let not_material = || EditorProjectError::NotEditableMaterial(asset_id.to_string());
    let material_type = document.type_header().ok_or_else(not_material)?;
    let descriptors = material_fields(&material_type).ok_or_else(not_material)?;
    let descriptor = descriptors
        .iter()
        .find(|descriptor| descriptor.key == field_key)
        .ok_or_else(|| EditorProjectError::UnknownMaterialField {
            material_type: material_type.clone(),
            field: field_key.to_string(),
        })?;
    document.edit(
        service,
        state,
        format!("Edit material {asset_id}.{field_key}"),
        None,
        |document| apply_material_field_edit(document, descriptor, value),
    )
}

/// One edit of the fields of a data asset or a settings category, as an
/// Inspector row or an extension makes it. Paths use the component path syntax,
/// such as `waves[2].delay`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataFieldEdit<'a> {
    /// Set the value at `path` from its inspector text.
    Set { path: &'a str, value: &'a str },
    /// Append to, remove from or reorder the array at `path`. An appended
    /// element holds the default of the array's element type; appending to
    /// an unset top-level array creates it.
    Array { path: &'a str, op: ComponentArrayOp },
}

/// Apply `edits` to the data asset `asset_id`, checked against its type's
/// harvested schema, as one journaled rewrite labelled `label`, so one undo
/// step reverts them all. With `expected`, the edits are refused unless the
/// source still holds that revision (see
/// [`project_asset_source_revision`](super::project_asset_source_revision)).
pub fn edit_project_data_fields_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    expected: Option<&acacia_asset::Sha256Digest>,
    label: &str,
    edits: &[DataFieldEdit<'_>],
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let document = AssetDocument::open(state, asset_id)?;
    let type_header = document
        .type_header()
        .ok_or_else(|| EditorProjectError::NotEditableDataAsset(asset_id.to_string()))?;
    let schema = data_type_schema(&document.project_dir, &type_header)
        .ok_or_else(|| not_editable_data_asset(asset_id, &type_header))?;
    edit_data_document(
        service,
        state,
        document,
        &schema,
        expected,
        label.to_string(),
        edits,
    )
}

/// Apply `edits` to the opened data asset `document` of type `schema`: every
/// edit is checked before any is applied.
pub(super) fn edit_data_document(
    service: &ProjectImportService,
    state: &mut EditorState,
    document: AssetDocument,
    schema: &DataTypeSchema,
    expected: Option<&acacia_asset::Sha256Digest>,
    label: String,
    edits: &[DataFieldEdit<'_>],
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let planned = edits
        .iter()
        .map(|edit| PlannedEdit::of(schema, *edit))
        .collect::<Result<Vec<_>, _>>()?;
    document.edit(service, state, label, expected, |document| {
        planned
            .into_iter()
            .try_for_each(|edit| edit.apply(document))
    })
}

/// A data field edit checked against the schema, ready to apply.
enum PlannedEdit<'a> {
    /// Set the value at `path`, or remove a top-level key left empty.
    Set {
        path: &'a str,
        edit: Option<DocumentEditOp>,
    },
    /// Edit the array at `path`, whose new elements hold `element`.
    Array {
        path: &'a str,
        op: ComponentArrayOp,
        element: acacia_binary::Value,
    },
    /// Pick the implementation of the top-level reference field `path` by
    /// the type id `value`.
    Reference {
        path: &'a str,
        contract: &'a ReferenceContract,
        value: &'a str,
    },
}

impl<'a> PlannedEdit<'a> {
    fn of(schema: &'a DataTypeSchema, edit: DataFieldEdit<'a>) -> Result<Self, EditorProjectError> {
        match edit {
            DataFieldEdit::Set { path, value } => match data_field_type(schema, path)? {
                FieldType::Reference { .. } if path.contains(['.', '[']) => {
                    Err(EditorProjectError::InvalidDataFieldValue {
                        field: path.to_string(),
                        message: "only a top-level reference field picks its implementation"
                            .to_string(),
                    })
                }
                FieldType::Reference { contract } => Ok(Self::Reference {
                    path,
                    contract,
                    value,
                }),
                leaf => Ok(Self::Set {
                    path,
                    edit: data_field_edit(leaf, path, value)?,
                }),
            },
            DataFieldEdit::Array { path, op } => match data_field_type(schema, path)? {
                FieldType::Array { element } => Ok(Self::Array {
                    path,
                    op,
                    element: default_value_for_type(element),
                }),
                _ => Err(EditorProjectError::InvalidDataFieldValue {
                    field: path.to_string(),
                    message: "the field is not an array".to_string(),
                }),
            },
        }
    }

    fn apply(self, document: &mut toml_edit::DocumentMut) -> Result<(), EditorProjectError> {
        match self {
            Self::Set {
                path,
                edit: Some(edit),
            } => apply_data_edit(document, path, &edit),
            Self::Set { path, edit: None } => {
                document.as_table_mut().remove(path);
                Ok(())
            }
            Self::Array { path, op, element } => {
                let top_level = !path.contains(['.', '[']);
                let edit = match (op, array_len(document, path)) {
                    (ComponentArrayOp::Insert, Some(len)) => DocumentEditOp::Insert {
                        index: len,
                        value: element,
                    },
                    (ComponentArrayOp::Insert, None) if top_level => {
                        DocumentEditOp::Set(acacia_binary::Value::Array(vec![element]))
                    }
                    (ComponentArrayOp::Remove(index), Some(_)) => DocumentEditOp::Remove { index },
                    (ComponentArrayOp::Move { from, to }, Some(_)) => {
                        DocumentEditOp::Move { from, to }
                    }
                    _ => {
                        return Err(EditorProjectError::InvalidDataFieldValue {
                            field: path.to_string(),
                            message: "the asset holds no array there".to_string(),
                        });
                    }
                };
                apply_data_edit(document, path, &edit)
            }
            Self::Reference {
                path,
                contract,
                value,
            } => apply_data_reference_type(document, path, contract, value),
        }
    }
}

/// The declared type of the value at `field_path` in a `schema` data asset.
fn data_field_type<'a>(
    schema: &'a DataTypeSchema,
    field_path: &str,
) -> Result<&'a FieldType, EditorProjectError> {
    let unknown = || EditorProjectError::UnknownDataField {
        data_type: schema.name.clone(),
        field: field_path.to_string(),
    };
    let segments = parse_field_path(field_path).ok_or_else(unknown)?;
    let (crate::state::FieldPathSeg::Key(root), rest) =
        segments.split_first().ok_or_else(unknown)?
    else {
        return Err(unknown());
    };
    let descriptor = schema
        .fields
        .iter()
        .find(|descriptor| &descriptor.key == root)
        .ok_or_else(unknown)?;
    resolve_leaf_type(&descriptor.ty, rest).ok_or_else(unknown)
}

/// The edit that sets the value at `field_path`, of type `leaf`, to the
/// inspector text `value`, or `None` to remove a top-level string or asset
/// reference left empty: an unset reference must not persist as an empty
/// string.
fn data_field_edit(
    leaf: &FieldType,
    field_path: &str,
    value: &str,
) -> Result<Option<DocumentEditOp>, EditorProjectError> {
    let invalid = |message: String| EditorProjectError::InvalidDataFieldValue {
        field: field_path.to_string(),
        message,
    };
    match leaf {
        FieldType::Array { .. } => {
            Err(invalid("an array changes through its elements".to_string()))
        }
        FieldType::AssetRef { .. } | FieldType::String => {
            let trimmed = value.trim();
            let top_level = !field_path.contains(['.', '[']);
            Ok((!trimmed.is_empty() || !top_level)
                .then(|| DocumentEditOp::Set(acacia_binary::Value::String(trimmed.to_string()))))
        }
        _ => parse_component_field_value(leaf, value, "data", field_path)
            .map(|parsed| Some(DocumentEditOp::Set(parsed)))
            .map_err(|error| invalid(error.to_string())),
    }
}

fn apply_data_edit(
    document: &mut toml_edit::DocumentMut,
    field_path: &str,
    edit: &DocumentEditOp,
) -> Result<(), EditorProjectError> {
    apply_document_edit(document, field_path, edit).map_err(|message| {
        EditorProjectError::InvalidDataFieldValue {
            field: field_path.to_string(),
            message,
        }
    })
}

/// Set the implementation a `[Reference]` field holds from the type picker's
/// `value`: an implementation's type id makes the field a fresh instance of it,
/// a table with only its `type` key, and `0` removes the key, which is null.
/// Picking the implementation the field already holds keeps its values.
fn apply_data_reference_type(
    document: &mut toml_edit::DocumentMut,
    key: &str,
    contract: &ReferenceContract,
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
    document[key] = toml_edit::Item::Value(toml_value(&parsed));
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

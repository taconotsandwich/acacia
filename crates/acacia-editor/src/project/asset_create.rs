use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use acacia_import::ProjectImportService;
use acacia_paths::project_relative::writable_project_relative_file;

use crate::data_fields::{DataTypeSchema, builtin_engine_data_schema};
use crate::state::EditorState;

use super::asset_import::show_imported_asset;
use super::asset_lifecycle::canonical_source_asset_type;
use super::asset_registry::{publish_registered_asset, show_registered_asset};
use super::data_types::package_editor_of_data_type;
use super::journal::take_back_files;
use super::paths::{open_project_dir_from_state, write_project_file_atomically};
use super::{
    EditorProjectError, ProjectImportOptions, import_project_file, load_data_asset_manifest, normalize_asset_stem,
};

/// Write `bytes` to the new project file `path` and import it. An import
/// that fails takes the file away again. Once the registry holds the asset
/// it is created, also when another asset of the project can't be read.
pub fn create_project_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    path: &str,
    bytes: &[u8],
) -> Result<AssetId, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let (path, file) = write_new_source(&project_dir, path, bytes)?;
    let outcome = import_project_file(service, &file, ProjectImportOptions::new(false))
        .map_err(|error| take_back_files(error.into(), &[(file, None)], &[]))?;
    show_imported_asset(service, state, &project_dir, &path, &outcome)?;
    Ok(outcome.asset_id)
}

/// Write `bytes` to the new project file `path` and register it under
/// the type it names, as [`create_project_asset`] does but leaving its import
/// for later. A source that can't be registered is taken away again.
pub fn create_unimported_project_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    path: &str,
    bytes: &[u8],
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let (path, file) = write_new_source(&project_dir, path, bytes)?;
    let store = canonical_source_asset_type(&file, &path)
        .and_then(|type_name| publish_registered_asset(service, &project_dir, &path, &type_name))
        .map_err(|error| take_back_files(error, &[(file, None)], &[]))?;
    show_registered_asset(service, state, &project_dir, &store, &path);
    Ok(())
}

/// Write `bytes` to `path`, which no project file may hold yet. Answers the
/// normalized path and the file.
fn write_new_source(project_dir: &Path, path: &str, bytes: &[u8]) -> Result<(String, PathBuf), EditorProjectError> {
    let (path, file) = writable_project_relative_file(project_dir, path)?;
    if file.exists() {
        return Err(EditorProjectError::AssetPathExists(file.display().to_string()));
    }
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    write_project_file_atomically(&file, bytes)?;
    Ok((path, file))
}

/// Create an unlit material asset at `assets/materials/<name>.acaciadata` with
/// the given base color and import it so it loads at runtime. Returns the new
/// asset's project-relative path and id.
pub fn create_material_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    name: &str,
    base_color: [f32; 4],
) -> Result<(String, AssetId), EditorProjectError> {
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/materials/{stem}.acaciadata");
    let [r, g, b, a] = base_color;
    let content = format!(
        "type = \"acacia.material.unlitmaterial\"\n\nbase_color = [{r}, {g}, {b}, {a}]\nalpha_mode = \"opaque\"\n"
    );
    let asset_id = create_project_asset(service, state, &relative_path, content.as_bytes())?;
    state.report_info(format!("Created material {stem}."), "assets");
    Ok((relative_path, asset_id))
}

/// Create a data asset at `assets/data/<stem>.acaciadata` for the harvested or
/// built-in engine data type named by `type_name` (its short or fully qualified
/// name) and import it so it loads at runtime. The file is a flat TOML document:
/// a `type` header set to the schema's short name followed by one line per
/// schema field seeded with the schema's default for it, else a zero value,
/// that round-trips through the inspector's parser.
pub fn create_data_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    type_name: &str,
    name: &str,
) -> Result<(String, AssetId), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let manifest = load_data_asset_manifest(&project_dir);
    let schema = manifest
        .lookup(type_name)
        .cloned()
        .or_else(|| builtin_engine_data_schema(type_name))
        .ok_or_else(|| match package_editor_of_data_type(type_name) {
            Some(editor) => EditorProjectError::PackageEditorDataType {
                data_type: type_name.to_string(),
                editor,
            },
            None => EditorProjectError::UnknownDataType(type_name.to_string()),
        })?;
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/data/{stem}.acaciadata");
    let asset_id = create_project_asset(
        service,
        state,
        &relative_path,
        default_data_asset_document(&schema).as_bytes(),
    )?;
    state.report_info(format!("Created {} data asset {stem}.", schema.name), "assets");
    Ok((relative_path, asset_id))
}

/// Build the initial TOML body for a freshly created data asset.
fn default_data_asset_document(schema: &DataTypeSchema) -> String {
    let mut document = format!("type = \"{}\"\n", schema.name);
    if !schema.fields.is_empty() {
        document.push('\n');
        for field in &schema.fields {
            let value = match &field.default {
                Some(value) => value.to_string(),
                None => match default_field_toml(&field.ty) {
                    Some(value) => value,
                    None => continue,
                },
            };
            document.push_str(&field.key);
            document.push_str(" = ");
            document.push_str(&value);
            document.push('\n');
        }
    }
    document
}

/// The zero/default value for a harvested field type, rendered as a TOML
/// literal, or `None` for a `[Reference]`: a null reference is an absent key.
fn default_field_toml(ty: &acacia_api_desc::FieldType) -> Option<String> {
    use acacia_api_desc::FieldType;

    Some(match ty {
        FieldType::Bool => "false".to_string(),
        FieldType::I8
        | FieldType::I16
        | FieldType::I32
        | FieldType::I64
        | FieldType::U8
        | FieldType::U16
        | FieldType::U32
        | FieldType::U64 => "0".to_string(),
        FieldType::F32 | FieldType::F64 => "0.0".to_string(),
        FieldType::String | FieldType::AssetRef { .. } | FieldType::EntityRef | FieldType::ComponentRef { .. } => {
            "\"\"".to_string()
        }
        FieldType::Reference { .. } => return None,
        FieldType::Vec2 => "[0.0, 0.0]".to_string(),
        FieldType::Vec3 => "[0.0, 0.0, 0.0]".to_string(),
        FieldType::Vec4 => "[0.0, 0.0, 0.0, 0.0]".to_string(),
        FieldType::Quat => "[0.0, 0.0, 0.0, 1.0]".to_string(),
        FieldType::Color => "[0.0, 0.0, 0.0, 1.0]".to_string(),
        FieldType::Enum { variants, .. } => match variants.first() {
            Some(variant) => format!("\"{variant}\""),
            None => "\"\"".to_string(),
        },
        FieldType::Array { .. } => "[]".to_string(),
        FieldType::Table { .. } | FieldType::Bytes | FieldType::Custom { .. } => "\"\"".to_string(),
    })
}

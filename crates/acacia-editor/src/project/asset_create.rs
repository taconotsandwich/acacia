use acacia_core::AssetId;
use acacia_import::ProjectImportService;

use crate::data_fields::{DataTypeSchema, builtin_engine_data_schema};
use crate::state::EditorState;

use super::data_types::package_editor_of_data_type;
use super::paths::open_project_dir_from_state;
use super::{
    EditorProjectError, import_project_asset, load_data_asset_manifest, normalize_asset_stem,
};

/// Create an unlit material asset at `assets/materials/<name>.acaciadata` with
/// the given base color and import it so it loads at runtime. Returns the new
/// asset's project-relative path and id.
pub fn create_material_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    name: &str,
    base_color: [f32; 4],
) -> Result<(String, AssetId), EditorProjectError> {
    #[cfg(not(feature = "editor-package-acacia-rendering"))]
    {
        let _ = (service, state, name, base_color);
        Err(EditorProjectError::EnginePackageDisabled(
            "acacia-rendering",
        ))
    }

    #[cfg(feature = "editor-package-acacia-rendering")]
    {
        let project_dir = open_project_dir_from_state(state)?;
        let stem = normalize_asset_stem(name)?;
        let relative_path = format!("assets/materials/{stem}.acaciadata");
        let material_path = project_dir.join(&relative_path);
        if material_path.exists() {
            return Err(EditorProjectError::AssetPathExists(
                material_path.display().to_string(),
            ));
        }
        if let Some(parent) = material_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let [r, g, b, a] = base_color;
        let content = format!(
            "type = \"acacia.material.unlitmaterial\"\n\nbase_color = [{r}, {g}, {b}, {a}]\nalpha_mode = \"opaque\"\n"
        );
        std::fs::write(&material_path, content)?;
        let asset_id = match import_project_asset(service, state, &relative_path, false) {
            Ok(id) => id,
            Err(err) => {
                let _ = std::fs::remove_file(&material_path);
                return Err(err);
            }
        };
        state.report_info(format!("Created material {stem}."), "assets");
        Ok((relative_path, asset_id))
    }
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
    let data_path = project_dir.join(&relative_path);
    if data_path.exists() {
        return Err(EditorProjectError::AssetPathExists(
            data_path.display().to_string(),
        ));
    }
    if let Some(parent) = data_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&data_path, default_data_asset_document(&schema))?;
    let asset_id = match import_project_asset(service, state, &relative_path, false) {
        Ok(id) => id,
        Err(err) => {
            let _ = std::fs::remove_file(&data_path);
            return Err(err);
        }
    };
    state.report_info(
        format!("Created {} data asset {stem}.", schema.name),
        "assets",
    );
    Ok((relative_path, asset_id))
}

/// Generate a primitive mesh (cube/sphere/plane/capsule), write it to
/// `assets/meshes/<name>.mesh` in the ACM runtime format, and import it so it
/// becomes a fully loadable `Mesh` asset (cache + registry). Returns the new
/// asset's project-relative path and id. This lets the editor create geometry
/// without an external modeling tool.
pub fn create_primitive_mesh_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    shape: &str,
    name: &str,
) -> Result<(String, AssetId), EditorProjectError> {
    #[cfg(not(feature = "editor-package-acacia-rendering3d"))]
    {
        let _ = (service, state, shape, name);
        Err(EditorProjectError::EnginePackageDisabled(
            "acacia-rendering3d",
        ))
    }

    #[cfg(feature = "editor-package-acacia-rendering3d")]
    {
        let project_dir = open_project_dir_from_state(state)?;
        let mesh = match shape {
            "cube" => acacia_mesh::cube_mesh(),
            "sphere" => acacia_mesh::sphere_mesh(32, 16),
            "plane" => acacia_mesh::plane_mesh(),
            "capsule" => acacia_mesh::capsule_mesh(32, 8),
            other => return Err(EditorProjectError::UnsupportedPrimitive(other.to_string())),
        };
        let stem = normalize_asset_stem(name)?;
        let relative_path = format!("assets/meshes/{stem}.mesh");
        let mesh_path = project_dir.join(&relative_path);
        if mesh_path.exists() {
            return Err(EditorProjectError::AssetPathExists(
                mesh_path.display().to_string(),
            ));
        }
        if let Some(parent) = mesh_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let bytes = acacia_mesh::encode_mesh(&mesh)
            .map_err(|error| EditorProjectError::AssetEncodeFailed(error.to_string()))?;
        std::fs::write(&mesh_path, bytes)?;
        let asset_id = match import_project_asset(service, state, &relative_path, false) {
            Ok(id) => id,
            Err(err) => {
                let _ = std::fs::remove_file(&mesh_path);
                return Err(err);
            }
        };
        state.report_info(format!("Created {shape} mesh {stem}."), "assets");
        Ok((relative_path, asset_id))
    }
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
        FieldType::I32 | FieldType::I64 | FieldType::U32 | FieldType::U64 => "0".to_string(),
        FieldType::F32 | FieldType::F64 => "0.0".to_string(),
        FieldType::String
        | FieldType::AssetRef { .. }
        | FieldType::EntityRef
        | FieldType::ComponentRef { .. } => "\"\"".to_string(),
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

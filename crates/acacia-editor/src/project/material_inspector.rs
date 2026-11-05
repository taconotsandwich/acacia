use std::path::Path;

use crate::material_fields::{MaterialFieldDescriptor, material_fields};
use crate::state::{
    FieldHints, InspectorField, asset_type_for_field, editor_kind_for_field, format_component_value,
};

use super::paths::{resolve_asset_source_file, source_path_from_registry_path};

/// If the registry entry resolves to a material `.acaciadata` source file, parse
/// it and build one editable inspector row per descriptor field. The section
/// group is "Material" — deliberately NOT "Asset", which the shell auto-promotes.
/// Any read/parse failure yields no extra rows (the asset stays inspectable).
pub(super) fn material_inspector_fields(
    project_dir: &Path,
    registry_path: &str,
) -> Vec<InspectorField> {
    let Some((material_type, table)) = read_material_document(project_dir, registry_path) else {
        return Vec::new();
    };
    let Some(descriptors) = material_fields(&material_type) else {
        return Vec::new();
    };

    descriptors
        .iter()
        .map(|descriptor| material_inspector_field(descriptor, &table))
        .collect()
}

/// Read the material source for `registry_path` and return its `type` header plus
/// the parsed TOML table, or `None` if the file is not a known material variant
/// (or cannot be read/parsed).
fn read_material_document(
    project_dir: &Path,
    registry_path: &str,
) -> Option<(String, acacia_binary::Table)> {
    let source_path = source_path_from_registry_path(registry_path);
    if !source_path.ends_with(".acaciadata") {
        return None;
    }
    let source_file = resolve_asset_source_file(project_dir, &source_path)
        .ok()
        .flatten()?;
    let text = std::fs::read_to_string(&source_file).ok()?;
    let table: acacia_binary::Table = toml::from_str(&text).ok()?;
    let material_type = table
        .get("type")
        .and_then(acacia_binary::Value::as_str)?
        .to_string();
    material_fields(&material_type)?;
    Some((material_type, table))
}

/// Build one editable "Material" inspector row for `descriptor`, reading its
/// current value (if present) out of the parsed material `table`.
fn material_inspector_field(
    descriptor: &MaterialFieldDescriptor,
    table: &acacia_binary::Table,
) -> InspectorField {
    let (editor_kind, enum_variants, _editable) = editor_kind_for_field(&descriptor.ty);
    let value = table
        .get(descriptor.key)
        .map(|stored| format_component_value(&descriptor.ty, stored))
        .unwrap_or_default();
    InspectorField {
        group: "Material".to_string(),
        name: descriptor.label.to_string(),
        value,
        raw_value: String::new(),
        editable: true,
        field_key: descriptor.key.to_string(),
        component: String::new(),
        editor_kind: editor_kind.to_string(),
        enum_variants,
        option_values: Vec::new(),
        is_script: false,
        is_overridden: false,
        revert_value: None,
        array_index: -1,
        fixed_size: false,
        // Material texture slots carry the canonical target catalog key so the
        // picker stays typed instead of falling back to every asset.
        asset_type: asset_type_for_field(&descriptor.ty),
        hints: FieldHints::default(),
    }
}

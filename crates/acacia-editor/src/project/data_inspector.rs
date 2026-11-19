use std::path::Path;

use acacia_api_desc::{FieldType, ReferenceContract, ReferenceImplementer};

use crate::data_fields::{DataAssetManifest, DataTypeSchema, builtin_engine_data_schema};
use crate::material_fields::is_material_type;
use crate::state::{
    InspectorField, asset_type_for_field, editor_kind_for_field, field_label,
    format_component_value, reference_type_option_values,
};

use super::data_types::package_editor_of_data_type;
use super::paths::{resolve_asset_source_file, source_path_from_registry_path};
use super::{is_animation_clip_data_type, is_timeline_type};

/// The read-only Kind meta label. A data asset reads as its concrete type with
/// the registry kind in parentheses ("WeaponStatsData (Data)"); game data assets
/// register under their concrete type name, so a kind equal to the type collapses
/// to the generic "(Data)" rather than repeating itself. Non-data assets show
/// their bare kind.
pub(super) fn data_kind_label(kind: &str, data_type_name: Option<&str>) -> String {
    match data_type_name {
        Some(type_name) if type_name == kind => format!("{type_name} (Data)"),
        Some(type_name) => format!("{type_name} ({kind})"),
        None => kind.to_string(),
    }
}

/// The data type's short name for a non-material `.acaciadata` data asset (its
/// `type` header, e.g. `WeaponStatsData`), or `None` for any other asset. Material
/// `.acaciadata` files return `None` here: their type is the shader, owned by the
/// material inspector path, so the shell never mislabels a material as a data type.
pub(super) fn data_type_name_for_entry(project_dir: &Path, registry_path: &str) -> Option<String> {
    let (type_header, _) = read_data_document(project_dir, registry_path)?;
    // Materials and timelines own dedicated inspector sections and Kind handling;
    // they are never relabelled as generic data types.
    (!is_material_type(&type_header) && !is_timeline_type(&type_header)).then_some(type_header)
}

/// Section group prefix used for read-only data-asset hint rows. Distinct from
/// any data type name so the row is never mistaken for an editable field group.
pub(super) const DATA_HINT_GROUP: &str = "Data";

/// If the registry entry resolves to a non-material `.acaciadata` source whose
/// `type` header matches a harvested data schema, build one editable inspector
/// row per schema field (group named after the data type). Mirrors material
/// inspector rows but is driven by the build-time [`DataAssetManifest`].
///
/// Precedence: a material header wins first (the material path already emitted
/// its rows and this returns nothing for it). Only when the file is a
/// `.acaciadata` with a non-material `type` header does this engage. If the
/// header is not in the manifest — the schema was never built, or the type is
/// unknown — it emits a single read-only hint row pointing the user at Build
/// Scripts, so a data asset is never silently un-inspectable.
pub(super) fn data_inspector_fields(
    project_dir: &Path,
    registry_path: &str,
    manifest: &DataAssetManifest,
) -> Vec<InspectorField> {
    let Some((type_header, table)) = read_data_document(project_dir, registry_path) else {
        return Vec::new();
    };

    // Material, timeline, and engine animation-clip headers are owned by their
    // dedicated inspector sections; never double up on generic data rows.
    if is_material_type(&type_header)
        || is_timeline_type(&type_header)
        || is_animation_clip_data_type(&type_header)
    {
        return Vec::new();
    }

    match manifest
        .lookup(&type_header)
        .cloned()
        .or_else(|| builtin_engine_data_schema(&type_header))
    {
        Some(schema) => data_schema_inspector_fields(&schema, &table),
        None => vec![match package_editor_of_data_type(&type_header) {
            Some(editor) => package_editor_hint_field(&type_header, editor),
            // An engine-defined type can never appear in the project's script
            // manifest (the `DataAssetGenerator` only harvests the game's own
            // source), so the "Run Build Scripts" advice would never clear. Show
            // an accurate engine-type hint instead. A non-engine miss keeps the
            // script-build prompt.
            None if is_engine_data_type(&type_header) => engine_data_hint_field(&type_header),
            None => data_hint_field(&type_header, manifest.is_empty()),
        }],
    }
}

/// Whether `type_header` names an engine-defined `AcaciaData` type. Engine data
/// types live in the `Acacia.Engine` namespace, so a fully-qualified header under
/// that namespace is engine-side and will never be harvested into a project's
/// script manifest — a `Build Scripts` prompt for it never clears.
fn is_engine_data_type(type_header: &str) -> bool {
    type_header.starts_with("Acacia.Engine.")
}

/// Read the source for `registry_path` and return its `type` header plus the
/// parsed TOML table, for ANY `.acaciadata` file (material or data). Returns
/// `None` if the file is not a `.acaciadata`, cannot be read/parsed, or carries
/// no `type` header.
pub(super) fn read_data_document(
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
    let type_header = table
        .get("type")
        .and_then(acacia_binary::Value::as_str)?
        .to_string();
    Some((type_header, table))
}

/// The rows of every harvested field, grouped under the data type's name.
fn data_schema_inspector_fields(
    schema: &DataTypeSchema,
    table: &acacia_binary::Table,
) -> Vec<InspectorField> {
    let mut rows = Vec::new();
    for descriptor in &schema.fields {
        data_field_rows(
            &mut rows,
            &schema.name,
            &descriptor.key,
            &descriptor.key,
            &descriptor.ty,
            table.get(&descriptor.key),
            &[],
        );
    }
    rows
}

/// The rows of the value `stored` at `path`, of type `ty`, labelled `label`
/// and sitting in the foldouts `foldout`: one editable row for a scalar, the
/// rows of each field for a table, and for an array a header row holding its
/// element count followed by each element's rows. An element that is a table
/// opens its own foldout, which starts with the element's row so it can move
/// or be removed. A value absent from the file renders empty, so its row is
/// always there to set it.
fn data_field_rows(
    rows: &mut Vec<InspectorField>,
    group: &str,
    label: &str,
    path: &str,
    ty: &FieldType,
    stored: Option<&acacia_binary::Value>,
    foldout: &[String],
) {
    match ty {
        FieldType::Table { fields } => {
            for field in fields
                .iter()
                .filter(|field| field.visibility.editor_visible)
            {
                data_field_rows(
                    rows,
                    group,
                    field_label(field),
                    &format!("{path}.{}", field.name),
                    &field.ty,
                    stored.and_then(|stored| stored.get(&field.name)),
                    foldout,
                );
            }
        }
        FieldType::Array { element } => {
            let elements = stored.and_then(acacia_binary::Value::as_array);
            let mut header = data_row(group, label, path, foldout);
            header.value = elements.map_or(0, Vec::len).to_string();
            header.editor_kind = "array-header".to_string();
            header.editable = true;
            rows.push(header);
            for (index, item) in elements.into_iter().flatten().enumerate() {
                let element_path = format!("{path}[{index}]");
                if let FieldType::Table { .. } = element.as_ref() {
                    let mut element_foldout = foldout.to_vec();
                    element_foldout.push(format!("{label} [{index}]"));
                    let mut row = data_row(
                        group,
                        &format!("[{index}]"),
                        &element_path,
                        &element_foldout,
                    );
                    row.array_index = index as i32;
                    row.editable = true;
                    rows.push(row);
                    data_field_rows(
                        rows,
                        group,
                        label,
                        &element_path,
                        element,
                        Some(item),
                        &element_foldout,
                    );
                } else {
                    let mut row = data_value_row(
                        group,
                        &format!("[{index}]"),
                        &element_path,
                        element,
                        Some(item),
                        foldout,
                    );
                    row.array_index = index as i32;
                    // The element moves and is removed even where its value
                    // has no widget, such as an array inside an array.
                    row.editable = true;
                    rows.push(row);
                }
            }
        }
        _ => rows.push(data_value_row(group, label, path, ty, stored, foldout)),
    }
}

/// The editable row of the scalar `stored` at `path`, of type `ty`.
fn data_value_row(
    group: &str,
    label: &str,
    path: &str,
    ty: &FieldType,
    stored: Option<&acacia_binary::Value>,
    foldout: &[String],
) -> InspectorField {
    if let FieldType::Reference { contract } = ty {
        return data_reference_row(group, label, path, ty, contract, stored, foldout);
    }
    let (editor_kind, enum_variants, editable) = editor_kind_for_field(ty);
    let mut row = data_row(group, label, path, foldout);
    row.value = stored
        .map(|stored| format_component_value(ty, stored))
        .unwrap_or_default();
    row.editable = editable;
    row.editor_kind = editor_kind.to_string();
    row.enum_variants = enum_variants;
    // `AssetRef<T>` fields carry the target asset's catalog key, which the
    // reference picker filters by. Bare refs and non-asset fields yield `None`.
    row.asset_type = asset_type_for_field(ty);
    row
}

fn data_row(group: &str, label: &str, path: &str, foldout: &[String]) -> InspectorField {
    let mut row = InspectorField::new(group, label, "");
    row.field_key = path.to_string();
    row.hints.foldout = foldout.to_vec();
    row
}

/// The type picker row of a `[Reference]` field: its current implementation and
/// every implementation of its base, `None` first. A pick sends the option at
/// the same index, the implementation's type id, or `0` for none. Only a
/// top-level field picks; a nested one only shows what it holds.
fn data_reference_row(
    group: &str,
    label: &str,
    path: &str,
    ty: &FieldType,
    contract: &ReferenceContract,
    stored: Option<&acacia_binary::Value>,
    foldout: &[String],
) -> InspectorField {
    let mut row = data_row(group, label, path, foldout);
    row.value = reference_display(contract, stored);
    if path.contains(['.', '[']) {
        row.editor_kind = "none".to_string();
        return row;
    }
    row.editable = true;
    row.editor_kind = "reference-type".to_string();
    row.enum_variants = std::iter::once("None".to_string())
        .chain(contract.implementers.iter().map(|i| i.full_name.clone()))
        .collect();
    row.option_values = reference_type_option_values(ty);
    row
}

/// The implementation a stored `[Reference]` table names with its `type` key,
/// by its full name as the picker lists it.
fn reference_display(
    contract: &ReferenceContract,
    stored: Option<&acacia_binary::Value>,
) -> String {
    let Some(stored) = stored else {
        return "None".to_string();
    };
    let Some(name) = stored
        .as_table()
        .and_then(|table| table.get("type"))
        .and_then(acacia_binary::Value::as_str)
    else {
        return "Missing type".to_string();
    };
    implementer_named(contract, name)
        .map(|implementer| implementer.full_name.clone())
        .unwrap_or_else(|| format!("Unknown type '{name}'"))
}

/// The implementation `name` means in a data asset's `type` key: its short
/// name or its full canonical name.
pub(super) fn implementer_named<'a>(
    contract: &'a ReferenceContract,
    name: &str,
) -> Option<&'a ReferenceImplementer> {
    contract.implementers.iter().find(|implementer| {
        implementer.full_name == name || short_type_name(&implementer.full_name) == name
    })
}

/// The short name a data asset's `type` key names an implementation by: the
/// last segment of its canonical name, without type arguments
/// (`Game.Burn<Game.Fire>` is `Burn`).
pub(super) fn short_type_name(full_name: &str) -> &str {
    let mut depth = 0usize;
    let (mut start, mut end) = (0, full_name.len());
    for (index, character) in full_name.char_indices() {
        match character {
            '<' => {
                if depth == 0 {
                    end = index;
                }
                depth += 1;
            }
            '>' => depth = depth.saturating_sub(1),
            '.' if depth == 0 => (start, end) = (index + 1, full_name.len()),
            _ => {}
        }
    }
    &full_name[start..end]
}

/// A single read-only row shown for a `.acaciadata` data file whose schema is not
/// available: either no manifest was built yet, or the `type` header is unknown
/// to the built manifest. The message tells the user how to get editable rows.
fn data_hint_field(type_header: &str, manifest_empty: bool) -> InspectorField {
    let value = if manifest_empty {
        "Run Build Scripts to edit this data asset.".to_string()
    } else {
        format!("Unknown data type '{type_header}'. Run Build Scripts to refresh the schema.")
    };
    InspectorField::new(DATA_HINT_GROUP, "Schema", value)
}

/// The read-only row shown for an engine-defined data type. Unlike
/// [`data_hint_field`], it does NOT point the user at Build Scripts: an engine
/// type is never harvested into the project's script manifest, so a build would
/// not produce editable rows for it.
fn engine_data_hint_field(type_header: &str) -> InspectorField {
    let value =
        format!("'{type_header}' is an engine-defined data type with no editable schema here.");
    InspectorField::new(DATA_HINT_GROUP, "Schema", value)
}

/// The read-only row shown for a type its package's editor authors: where to
/// edit it, in place of fields the Inspector would write past that editor's
/// checks.
fn package_editor_hint_field(type_header: &str, editor: &str) -> InspectorField {
    let value = format!(
        "'{type_header}' is authored in the {editor} editor. Open the asset to edit it there."
    );
    InspectorField::new(DATA_HINT_GROUP, "Schema", value)
}

use std::path::Path;

use acacia_api_desc::{ReferenceContract, ReferenceImplementer};

use crate::data_fields::{
    DataAssetManifest, DataFieldDescriptor, DataTypeSchema, builtin_engine_data_schema,
};
use crate::material_fields::is_material_type;
use crate::state::{
    FieldHints, InspectorField, asset_type_for_field, editor_kind_for_field,
    format_component_value, reference_type_option_values,
};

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
        // An engine-defined type can never appear in the project's script manifest
        // (the `DataAssetGenerator` only harvests the game's own source), so the
        // "Run Build Scripts" advice would never clear. Show an accurate engine-type
        // hint instead. A non-engine miss keeps the script-build prompt.
        None if is_engine_data_type(&type_header) => vec![engine_data_hint_field(&type_header)],
        None => vec![data_hint_field(&type_header, manifest.is_empty())],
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

/// One editable row per harvested field, grouped under the data type's name.
/// Array fields render read-only (their formatted summary) because the asset
/// edit path has no structural array-mutation callback (see
/// `set_project_data_field_journaled`); scalars and enums are fully editable.
fn data_schema_inspector_fields(
    schema: &DataTypeSchema,
    table: &acacia_binary::Table,
) -> Vec<InspectorField> {
    schema
        .fields
        .iter()
        .map(|descriptor| data_inspector_field(&schema.name, descriptor, table))
        .collect()
}

/// Build one inspector row for a harvested data field, reading its current value
/// (if present) from the parsed `table`. A field absent from the file renders the
/// type's empty/default value (an empty string for scalars, an empty summary for
/// arrays) so the row is always present and editable to set it.
fn data_inspector_field(
    type_name: &str,
    descriptor: &DataFieldDescriptor,
    table: &acacia_binary::Table,
) -> InspectorField {
    use acacia_api_desc::FieldType;

    if let FieldType::Reference { contract } = &descriptor.ty {
        return data_reference_field(type_name, descriptor, contract, table);
    }
    let (editor_kind, enum_variants, editable) = editor_kind_for_field(&descriptor.ty);
    // Arrays are inline-non-editable here: `editor_kind_for_field` already returns
    // ("none", _, false) for them, so the row is read-only and shows the formatted
    // value. Scalars/enums stay editable.
    let value = match table.get(&descriptor.key) {
        Some(stored) => format_component_value(&descriptor.ty, stored),
        None => match &descriptor.ty {
            FieldType::Array { .. } => "0".to_string(),
            _ => String::new(),
        },
    };
    InspectorField {
        group: type_name.to_string(),
        name: descriptor.key.clone(),
        value,
        raw_value: String::new(),
        editable,
        field_key: descriptor.key.clone(),
        component: String::new(),
        editor_kind: editor_kind.to_string(),
        enum_variants,
        option_values: Vec::new(),
        is_script: false,
        is_overridden: false,
        revert_value: None,
        array_index: -1,
        fixed_size: false,
        // `AssetRef<T>` fields now appear in the harvested schema, so
        // `asset_type_for_field` pulls the descriptor key (the target asset's
        // catalog key) out for the reference picker to filter by kind. Bare
        // refs and non-asset fields yield `None`.
        asset_type: asset_type_for_field(&descriptor.ty),
        hints: FieldHints::default(),
    }
}

/// The type picker row of a `[Reference]` field: its current implementation and
/// every implementation of its base, `None` first. A pick sends the option at
/// the same index, the implementation's type id, or `0` for none.
fn data_reference_field(
    type_name: &str,
    descriptor: &DataFieldDescriptor,
    contract: &ReferenceContract,
    table: &acacia_binary::Table,
) -> InspectorField {
    InspectorField {
        editable: true,
        field_key: descriptor.key.clone(),
        editor_kind: "reference-type".to_string(),
        enum_variants: std::iter::once("None".to_string())
            .chain(contract.implementers.iter().map(|i| i.full_name.clone()))
            .collect(),
        option_values: reference_type_option_values(&descriptor.ty),
        ..InspectorField::new(
            type_name,
            descriptor.key.as_str(),
            reference_display(contract, table.get(&descriptor.key)),
        )
    }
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

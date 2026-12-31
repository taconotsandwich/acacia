use std::path::Path;

use acacia_api_desc::{DescriptorValue, FieldDescriptor, FieldType};
use acacia_node::SerializedReferenceTable;

use super::script_model::MANAGED_SCRIPT_KEY_PREFIX;
use super::value_format::{read_settings_table, settings_csv_slots};

/// Map a [`FieldType`] to the widget kind the inspector renders, the enum
/// variants (empty unless the type is an enum), and whether the row is editable.
/// Inline-uneditable types (`Table`/`Array`/`Bytes`/`Custom`) degrade to a
/// read-only "none" row so their presence is never hidden.
pub(crate) fn editor_kind_for_field(ty: &FieldType) -> (&'static str, Vec<String>, bool) {
    match ty {
        FieldType::Bool => ("bool", Vec::new(), true),
        FieldType::Enum { variants, .. } => ("enum", variants.clone(), true),
        // Unsigned integers render through a digit-only integer field: the type
        // cannot hold a sign or fraction, so the widget rejects both up front
        // instead of leaving them to fail at commit time. Signed integers keep
        // the free-text field (a leading minus must stay typeable) and the
        // commit parse still enforces whole numbers.
        FieldType::U8 | FieldType::U16 | FieldType::U32 | FieldType::U64 => ("int", Vec::new(), true),
        FieldType::I8
        | FieldType::I16
        | FieldType::I32
        | FieldType::I64
        | FieldType::F32
        | FieldType::F64
        | FieldType::String => ("text", Vec::new(), true),
        FieldType::Vec2 => ("vec2", Vec::new(), true),
        FieldType::Vec3 => ("vec3", Vec::new(), true),
        FieldType::Vec4 => ("vec4", Vec::new(), true),
        FieldType::Quat => ("quat", Vec::new(), true),
        FieldType::Color => ("color", Vec::new(), true),
        FieldType::AssetRef { .. } => ("asset", Vec::new(), true),
        FieldType::EntityRef | FieldType::ComponentRef { .. } => ("node", Vec::new(), true),
        FieldType::Reference { .. } => ("none", Vec::new(), false),
        FieldType::Table { .. } | FieldType::Array { .. } | FieldType::Bytes | FieldType::Custom { .. } => {
            ("none", Vec::new(), false)
        }
    }
}

pub(crate) fn is_unsettable_enum(field: &FieldDescriptor) -> bool {
    field.default_value.is_none() && matches!(field.ty, FieldType::Enum { .. })
}

pub(crate) fn unsettable_enum_picker(field: &FieldDescriptor) -> Option<(Vec<String>, Vec<String>)> {
    if !is_unsettable_enum(field) {
        return None;
    }
    let FieldType::Enum { variants, .. } = &field.ty else {
        return None;
    };
    let labels = std::iter::once("Not set".to_string())
        .chain(variants.iter().cloned())
        .collect();
    let option_values = std::iter::once(String::new()).chain(variants.iter().cloned()).collect();
    Some((labels, option_values))
}

/// The picker value that sets an unset group of settings; the empty value
/// clears it, as it clears an unset enum.
pub(crate) const GROUP_SET: &str = "Set";

/// Whether `field` is a group of settings its component may leave unset: a
/// table that declares no default.
pub(crate) fn is_unsettable_table(field: &FieldDescriptor) -> bool {
    field.default_value.is_none() && matches!(field.ty, FieldType::Table { .. })
}

/// Whether an empty value takes `field` out of its component's table.
pub(crate) fn is_unsettable(field: &FieldDescriptor) -> bool {
    is_unsettable_enum(field) || is_unsettable_table(field)
}

/// The labels and option values of the row that says whether a group of
/// settings is set.
pub(crate) fn unsettable_table_picker() -> (Vec<String>, Vec<String>) {
    (
        vec!["Not set".to_string(), GROUP_SET.to_string()],
        vec![String::new(), GROUP_SET.to_string()],
    )
}

/// What the row of a field that may be unset shows in place of a value:
/// `"Not set"` for an unset enum or group, and [`GROUP_SET`] for a group
/// that is set, whose settings have rows of their own. `None` for every
/// field that shows its value.
pub(crate) fn unsettable_display(field: &FieldDescriptor, stored: Option<&acacia_binary::Value>) -> Option<String> {
    match stored {
        None if is_unsettable(field) => Some("Not set".to_string()),
        Some(_) if is_unsettable_table(field) => Some(GROUP_SET.to_string()),
        _ => None,
    }
}

pub(crate) fn reference_type_option_values(ty: &FieldType) -> Vec<String> {
    match ty {
        FieldType::Reference { contract } => std::iter::once("0".to_string())
            .chain(
                contract
                    .implementers
                    .iter()
                    .map(|implementer| implementer.type_id.to_string()),
            )
            .collect(),
        _ => Vec::new(),
    }
}

pub(crate) fn reference_picker_display(
    ty: &FieldType,
    refs: &SerializedReferenceTable,
    stored: Option<&acacia_binary::Value>,
    default: Option<&DescriptorValue>,
) -> Option<String> {
    let FieldType::Reference { contract } = ty else {
        return None;
    };
    let rid = stored
        .and_then(acacia_binary::Value::as_integer)
        .and_then(|value| u64::try_from(value).ok())
        .or_else(|| default.and_then(|value| value.0.as_u64()))
        .unwrap_or(0);
    if rid == 0 {
        return Some("Not set".to_string());
    }
    let Some(entry) = refs.get(rid) else {
        return Some(format!("Missing RID {rid}"));
    };
    Some(
        contract
            .implementers
            .iter()
            .find(|implementer| implementer.type_id == entry.type_id())
            .map(|implementer| implementer.full_name.clone())
            .unwrap_or_else(|| format!("Unsupported type {}", entry.type_id())),
    )
}

/// The number of distinct layers a 32-bit layer mask addresses, and the number
/// of name slots the editor resolves for the layer-mask checklist (one per bit).
pub(crate) const LAYER_COUNT: usize = 32;

/// If `field` carries the `Flags` attribute (set by the builtin layer-mask
/// descriptors and the C# `[Flags]` mapping), return the attribute-supplied
/// names, otherwise `None`. The names list is `Some(empty)` when the attribute
/// is a bare marker (the builtin masks), which signals the inspector to fall
/// back to project-authored layer names; a C# `[Flags(names: [...])]` field
/// carries explicit names that take precedence.
pub fn flags_attribute_names(field: &FieldDescriptor) -> Option<Vec<String>> {
    let attribute = field.attributes.iter().find(|attribute| {
        matches!(
            attribute.name.as_str(),
            "Flags" | "RenderLayers" | "PhysicsLayers" | "ZoneLayers"
        )
    })?;
    let names = attribute
        .arguments
        .get("names")
        .and_then(|value| value.as_array())
        .map(|array| {
            array
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Some(names)
}

/// The project's own `InspectorAttribute` subclasses on `field`, by the
/// descriptor key the generator names each one with (the managed script key
/// prefix and the attribute's full name, or its Rust descriptor key), in the order written. A field
/// carrying one keeps the row its type and engine attributes give it, unless
/// a `FieldDrawer` draws one of them: then the first such one is drawn in
/// place of the row.
pub fn inspector_attribute_keys(field: &FieldDescriptor) -> impl Iterator<Item = &str> {
    field
        .attributes
        .iter()
        .map(|attribute| attribute.name.as_str())
        .filter(|name| name.starts_with(MANAGED_SCRIPT_KEY_PREFIX) || name.starts_with("script://Rust/"))
}

/// Like `editor_kind_for_field` but consults the descriptor's attributes
/// first: a `U32` field flagged as a 32-bit bitmask (the physics layer masks,
/// the `RenderLayers` membership mask, and any C# `[Flags]` field) renders through
/// the layer-mask checklist ("flags") rather than the digit-only integer widget.
/// Every other field defers to the type-only mapping.
pub fn editor_kind_for_descriptor_field(field: &FieldDescriptor) -> (&'static str, Vec<String>, bool) {
    if let FieldType::Reference { contract } = &field.ty {
        return (
            "reference-type",
            std::iter::once("Not set".to_string())
                .chain(
                    contract
                        .implementers
                        .iter()
                        .map(|implementer| implementer.full_name.clone()),
                )
                .collect(),
            true,
        );
    }
    if matches!(
        field.ty,
        FieldType::U8 | FieldType::U16 | FieldType::U32 | FieldType::U64
    ) && flags_attribute_names(field).is_some()
    {
        return ("flags", Vec::new(), true);
    }
    editor_kind_for_field(&field.ty)
}

/// Resolve mask labels from the field's explicit render or physics namespace.
/// Generic Flags fields use their attribute names; blank slots use Layer N.
pub fn resolve_layer_names(project_dir: &Path, field: &FieldDescriptor) -> Vec<String> {
    let attribute_names = flags_attribute_names(field).unwrap_or_default();
    let key = field
        .attributes
        .iter()
        .find_map(|attribute| match attribute.name.as_str() {
            "RenderLayers" => Some("render_layers"),
            "PhysicsLayers" => Some("collision"),
            "ZoneLayers" => Some("zone_layers"),
            _ => None,
        });
    let table = key.and_then(|key| read_settings_table(project_dir, acacia_app::SettingsScope::Project, key));
    let authored = settings_csv_slots(table.as_ref(), "layer_names", LAYER_COUNT);
    (0..LAYER_COUNT)
        .map(|index| {
            let authored = authored.get(index).map(String::as_str).unwrap_or("").trim();
            if !authored.is_empty() {
                return authored.to_string();
            }
            let attribute = attribute_names.get(index).map(String::as_str).unwrap_or("").trim();
            if !attribute.is_empty() {
                return attribute.to_string();
            }
            format!("Layer {index}")
        })
        .collect()
}

/// Decode a layer mask into a short, readable summary for the collapsed row.
/// Renders `None` for an empty mask, `All` when every bit is set, the single
/// layer's name when exactly one bit is set, and otherwise the first set
/// layer's name plus a `(+N)` overflow count. `names` is the resolved 32-name
/// list from [`resolve_layer_names`].
pub fn format_layer_mask_summary(mask: u32, names: &[String]) -> String {
    if mask == 0 {
        return "None".to_string();
    }
    if mask == u32::MAX {
        return "All".to_string();
    }
    let set: Vec<usize> = (0..LAYER_COUNT).filter(|bit| mask & (1u32 << bit) != 0).collect();
    let layer_name = |bit: usize| {
        names
            .get(bit)
            .filter(|name| !name.is_empty())
            .cloned()
            .unwrap_or_else(|| format!("Layer {bit}"))
    };
    match set.as_slice() {
        [] => "None".to_string(),
        [only] => layer_name(*only),
        [first, rest @ ..] => format!("{} (+{})", layer_name(*first), rest.len()),
    }
}

/// The descriptor key of the asset type an `AssetRef` field expects (e.g.
/// `"acacia.image.texture"`), used by the reference picker to list only assets of that kind.
/// `None` for a bare `AssetRef` (no declared type) and for every non-asset
/// field type, in which case the picker falls back to all assets.
pub fn asset_type_for_field(ty: &FieldType) -> Option<String> {
    match ty {
        FieldType::AssetRef { asset_type } => asset_type
            .as_ref()
            .map(|asset_type| asset_type.key.as_str().to_string()),
        FieldType::ComponentRef { component_type } => Some(component_type.key.as_str().to_string()),
        _ => None,
    }
}

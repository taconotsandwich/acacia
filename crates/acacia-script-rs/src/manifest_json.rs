//! The renderers for the canonical JSON manifest: how a script-bearing image
//! turns its own `#[script]` and `#[data]` records into the document
//! [`acacia_script_manifest`] defines.
//!
//! Two producers render the same document. An image that statically links the
//! scripts builds it from its in-graph registries
//! ([`render_manifest_from_registry`]); a tool that holds only a compiled plugin
//! registers the manifest that plugin exports across the ABI and renders the
//! resulting host tables through [`render_manifest_from_registries`]. Both paths
//! end at one renderer over one validated table shape, so the document cannot
//! drift between them - which is what lets a consumer read the JSON instead of
//! loading the plugin.
//!
//! The rendering is *canonical*, so equality is byte equality:
//!
//! - scripts and data types are sorted by name, then by id;
//! - layout claims are sorted by axis, then by name;
//! - authored fields and declared-access lists keep declaration order, which is
//!   the order the derive emits and therefore identical on both paths;
//! - object keys are sorted, because the document is rendered through
//!   [`serde_json::Value`], whose maps are ordered;
//! - every number is a JSON number. A field default that is not a finite float
//!   has no JSON number, so it renders as its authored text rather than
//!   silently becoming null - the same choice the editor's manifest makes.

use alloc::borrow::ToOwned;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use acacia_binary::Value;
use acacia_script_manifest::{
    DataJson, FieldAttributeJson, FieldContainer as DocumentContainer, FieldJson,
    FieldKind as DocumentFieldKind, LayoutClaimJson, SCRIPT_MANIFEST_JSON_SCHEMA, ScriptJson,
    ScriptManifestJson,
};
use acacia_scripting_core::ScriptReferenceFieldRegistry;

use crate::access::AccessAxis;
use crate::registry::records::{
    FieldAttribute, FieldContainer, FieldKind, InspectorArgument, InspectorValue,
    SCRIPT_ABI_REVISION,
};
use crate::registry::{
    DataTypeEntry, DeclaredLayoutClaim, NativeDataRegistry, NativeScriptRegistry, ScriptFieldInfo,
    ScriptTypeEntry, node_ref_field,
};

/// Render two already-registered host tables.
///
/// This is the ABI-side constructor: a caller that loaded a plugin registers the
/// manifest it exports and hands the resulting tables here, so the document is
/// rendered from records that passed the very same validation the in-graph path
/// runs.
pub fn render_manifest_from_registries(
    scripts: &NativeScriptRegistry,
    data: &NativeDataRegistry,
) -> ScriptManifestJson {
    let mut script_entries: Vec<ScriptJson> = scripts.iter().map(script_json).collect();
    script_entries.sort_by(|left, right| {
        left.name
            .cmp(&right.name)
            .then(left.type_id.cmp(&right.type_id))
    });
    let mut data_entries: Vec<DataJson> = data.iter().map(data_json).collect();
    data_entries.sort_by(|left, right| {
        left.name
            .cmp(&right.name)
            .then(left.type_id.cmp(&right.type_id))
    });
    ScriptManifestJson {
        schema: SCRIPT_MANIFEST_JSON_SCHEMA,
        abi_revision: SCRIPT_ABI_REVISION,
        scripts: script_entries,
        data: data_entries,
    }
}

/// Render the `#[script]` and `#[data]` types linked into *this* image.
///
/// The in-graph constructor: it stages this binary's own record slices through
/// the registries and renders them, with no plugin artifact and no dynamic
/// loading anywhere in the path.
#[cfg(feature = "plugin")]
pub fn render_manifest_from_registry() -> Result<ScriptManifestJson, crate::registry::RegistryError>
{
    let mut scripts = NativeScriptRegistry::new();
    let mut data = NativeDataRegistry::new();
    crate::registry::register_linked_native(&mut scripts, &mut data, None)?;
    Ok(render_manifest_from_registries(&scripts, &data))
}

/// The authored node-reference metadata a document declares.
///
/// The same projection
/// [`NativeScriptRegistry::script_reference_fields`](crate::registry::NativeScriptRegistry::script_reference_fields)
/// takes off registered host tables, taken off the document instead: every
/// `node_ref` field of every script, under the script's derived name, every
/// renamed field's former keys and every renamed script's former names. A consumer
/// that reads the JSON therefore learns exactly what a consumer that loaded the
/// plugin learned, and the differential over the two producers keeps proving the
/// documents they render identical.
///
/// The scripts are already sorted by name, so the registration order - and with
/// it the message of a duplicate-name error - is the canonical one.
pub fn document_script_reference_fields(
    document: &ScriptManifestJson,
) -> Result<ScriptReferenceFieldRegistry, String> {
    let node_ref = DocumentFieldKind::NodeRef.as_str();
    let mut references = ScriptReferenceFieldRegistry::new();
    for script in &document.scripts {
        let fields = script
            .fields
            .iter()
            .filter_map(|field| {
                let map_value = field.fields.get(1).map(|value| value.kind.as_str());
                node_ref_field(
                    &field.name,
                    record_container(field.container),
                    field.kind == node_ref,
                    map_value == Some(node_ref),
                )
            })
            .collect();
        references.register_script(script.name.as_str(), fields)?;
        let renamed = script
            .fields
            .iter()
            .filter(|field| !field.former_names.is_empty())
            .map(|field| (field.name.clone(), field.former_names.clone()))
            .collect();
        references.register_former_keys(script.name.as_str(), renamed);
        references.register_former_script_names(script.name.as_str(), script.former_names.clone());
    }
    Ok(references)
}

/// The document kind an ABI [`FieldKind`] renders as. The two vocabularies are
/// separate on purpose: the document's travels with the document, so a reader
/// maps a kind name back without the records it was rendered from.
pub fn field_kind_json(kind: FieldKind) -> DocumentFieldKind {
    match kind {
        FieldKind::Bool => DocumentFieldKind::Bool,
        FieldKind::I8 => DocumentFieldKind::I8,
        FieldKind::I16 => DocumentFieldKind::I16,
        FieldKind::I32 => DocumentFieldKind::I32,
        FieldKind::I64 => DocumentFieldKind::I64,
        FieldKind::U8 => DocumentFieldKind::U8,
        FieldKind::U16 => DocumentFieldKind::U16,
        FieldKind::U32 => DocumentFieldKind::U32,
        FieldKind::U64 => DocumentFieldKind::U64,
        FieldKind::F32 => DocumentFieldKind::F32,
        FieldKind::F64 => DocumentFieldKind::F64,
        FieldKind::Char => DocumentFieldKind::Char,
        FieldKind::String => DocumentFieldKind::String,
        FieldKind::Vec2 => DocumentFieldKind::Vec2,
        FieldKind::Vec3 => DocumentFieldKind::Vec3,
        FieldKind::Vec4 => DocumentFieldKind::Vec4,
        FieldKind::Quat => DocumentFieldKind::Quat,
        FieldKind::NodeRef => DocumentFieldKind::NodeRef,
        FieldKind::AssetRef => DocumentFieldKind::AssetRef,
        FieldKind::Table => DocumentFieldKind::Table,
        FieldKind::Enum => DocumentFieldKind::Enum,
    }
}

/// The stable document name of a [`FieldKind`].
pub fn field_kind_name(kind: FieldKind) -> &'static str {
    field_kind_json(kind).as_str()
}

/// The stable document name of an [`AccessAxis`]. Spelled in full rather than
/// with the authored `read` / `write` keywords, which only disambiguate inside
/// an `access(..)` list.
pub fn access_axis_name(axis: AccessAxis) -> &'static str {
    match axis {
        AccessAxis::ComponentRead => "component_read",
        AccessAxis::ComponentWrite => "component_write",
        AccessAxis::ResourceRead => "resource_read",
        AccessAxis::ResourceWrite => "resource_write",
        AccessAxis::EventRead => "event_read",
    }
}

fn script_json(entry: &ScriptTypeEntry) -> ScriptJson {
    let mut layout_claims: Vec<LayoutClaimJson> =
        entry.layout_claims().iter().map(claim_json).collect();
    layout_claims
        .sort_by(|left, right| left.axis.cmp(&right.axis).then(left.name.cmp(&right.name)));
    ScriptJson {
        name: entry.name().as_str().to_owned(),
        type_id: entry.type_id().0,
        callback_mask: entry.callback_mask().0,
        execution_order: entry.execution_order(),
        size: entry.size(),
        align: entry.align(),
        component_reads: entry.component_reads().to_vec(),
        component_writes: entry.component_writes().to_vec(),
        resource_reads: entry.resource_reads().to_vec(),
        resource_writes: entry.resource_writes().to_vec(),
        event_reads: entry.event_reads().to_vec(),
        fields: entry.fields().iter().map(field_json).collect(),
        layout_claims,
        menu: entry.presentation().menu.map(str::to_owned),
        menu_order: entry.presentation().menu_order,
        hide_in_menu: entry.presentation().hide_in_menu,
        help_url: entry.presentation().help_url.map(str::to_owned),
        icon: entry.presentation().icon.map(str::to_owned),
        selection_base: entry.presentation().selection_base,
        requires: entry.requires().to_vec(),
        former_names: entry.former_names().to_vec(),
    }
}

fn data_json(entry: &DataTypeEntry) -> DataJson {
    DataJson {
        name: entry.name().as_str().to_owned(),
        type_id: entry.type_id().0,
        size: entry.size(),
        align: entry.align(),
        fields: entry.fields().iter().map(field_json).collect(),
    }
}

fn document_container(container: FieldContainer) -> DocumentContainer {
    match container {
        FieldContainer::Single => DocumentContainer::Single,
        FieldContainer::List => DocumentContainer::List,
        FieldContainer::Set => DocumentContainer::Set,
        FieldContainer::Dictionary => DocumentContainer::Dictionary,
    }
}

fn record_container(container: DocumentContainer) -> FieldContainer {
    match container {
        DocumentContainer::Single => FieldContainer::Single,
        DocumentContainer::List => FieldContainer::List,
        DocumentContainer::Set => FieldContainer::Set,
        DocumentContainer::Dictionary => FieldContainer::Dictionary,
    }
}

fn field_json(field: &ScriptFieldInfo) -> FieldJson {
    FieldJson {
        name: field.name.clone(),
        kind: field_kind_name(field.kind).to_owned(),
        container: document_container(field.container),
        asset_type: field.asset_type.clone(),
        default: field.default.as_ref().map(authored_json),
        attributes: field.attributes.iter().map(attribute_json).collect(),
        former_names: field
            .former_names
            .iter()
            .map(|&name| name.to_owned())
            .collect(),
        fields: field.children.iter().map(field_json).collect(),
        variants: field
            .variants
            .iter()
            .map(|&variant| variant.to_owned())
            .collect(),
    }
}

/// One field attribute under the name and arguments the matching C# field
/// attribute has in a C# script's descriptor, so the editor reads both alike.
/// An inspector attribute keeps its derived `<crate>::<Type>` name, which the
/// editor turns into its descriptor key, and its fields by name, or `null`
/// when it gives none, as a C# attribute without arguments has.
fn attribute_json(attribute: &FieldAttribute) -> FieldAttributeJson {
    let text = |key: &str, value: &str| serde_json::json!({ key: value });
    let (name, arguments) = match *attribute {
        FieldAttribute::Name(name) => ("InspectorName", text("displayName", name)),
        FieldAttribute::Order(order) => ("InspectorOrder", serde_json::json!({ "order": order })),
        FieldAttribute::Tooltip(tooltip) => ("Tooltip", text("text", tooltip)),
        FieldAttribute::Range { min, max } => (
            "Range",
            serde_json::json!({ "min": float_json(min), "max": float_json(max) }),
        ),
        FieldAttribute::Group(label) => ("Group", text("label", label)),
        FieldAttribute::EndGroup => ("EndGroup", serde_json::Value::Null),
        FieldAttribute::Hide => ("HideInInspector", serde_json::Value::Null),
        FieldAttribute::FilePath(filter) => ("FilePath", text("filter", filter)),
        FieldAttribute::FolderPath => ("DirPath", serde_json::Value::Null),
        FieldAttribute::Bitmask(names) => ("Flags", serde_json::json!({ "names": names })),
        FieldAttribute::Inspector { name, arguments } => (name, inspector_arguments(arguments)),
    };
    FieldAttributeJson {
        name: name.to_owned(),
        arguments,
    }
}

fn inspector_arguments(arguments: &[InspectorArgument]) -> serde_json::Value {
    if arguments.is_empty() {
        return serde_json::Value::Null;
    }
    let value = |value: InspectorValue| match value {
        InspectorValue::Bool(value) => serde_json::Value::Bool(value),
        InspectorValue::Int(value) => serde_json::Value::from(value),
        InspectorValue::Float(value) => serde_json::Number::from_f64(value)
            .map_or(serde_json::Value::Null, serde_json::Value::Number),
        InspectorValue::Str(value) => serde_json::Value::String(value.to_owned()),
    };
    serde_json::Value::Object(
        arguments
            .iter()
            .map(|argument| (argument.name.to_owned(), value(argument.value)))
            .collect(),
    )
}

/// An `f32` as the JSON number with its shortest decimal, the one C# writes
/// for the same float: widening first would turn `0.1` into
/// `0.10000000149011612`. Registration has already ruled out a non-finite one.
fn float_json(value: f32) -> serde_json::Value {
    value
        .to_string()
        .parse::<f64>()
        .ok()
        .and_then(serde_json::Number::from_f64)
        .map_or(serde_json::Value::Null, serde_json::Value::Number)
}

fn claim_json(claim: &DeclaredLayoutClaim) -> LayoutClaimJson {
    LayoutClaimJson {
        name: claim.name.clone(),
        axis: access_axis_name(claim.axis).to_owned(),
        size: claim.size,
        align: claim.align,
    }
}

/// One decoded authored default in JSON shape. A non-finite float has no JSON
/// number, so it keeps its authored text instead of becoming null.
fn authored_json(value: &Value) -> serde_json::Value {
    match value {
        Value::Boolean(value) => serde_json::Value::Bool(*value),
        Value::Integer(value) => serde_json::Value::from(*value),
        Value::Float(value) => serde_json::Number::from_f64(*value)
            .map(serde_json::Value::Number)
            .unwrap_or_else(|| serde_json::Value::String(value.to_string())),
        Value::String(value) | Value::Datetime(value) => serde_json::Value::String(value.clone()),
        Value::Array(values) => {
            serde_json::Value::Array(values.iter().map(authored_json).collect())
        }
        Value::Table(entries) => serde_json::Value::Object(
            entries
                .iter()
                .map(|(key, value)| (key.clone(), authored_json(value)))
                .collect(),
        ),
    }
}

#[cfg(test)]
#[path = "tests/manifest_json.rs"]
mod tests;

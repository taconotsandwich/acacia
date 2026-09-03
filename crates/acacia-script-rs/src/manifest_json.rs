//! The canonical JSON manifest: what a script-bearing image publishes about its
//! own `#[script]` and `#[data]` types.
//!
//! Two producers render the same document. An image that statically links the
//! scripts builds it from its in-graph registries
//! ([`ScriptManifestJson::from_registry`]); a tool that holds only a compiled
//! plugin registers the manifest that plugin exports across the ABI and renders
//! the resulting host tables through
//! [`ScriptManifestJson::from_registries`]. Both paths end at one renderer over
//! one validated table shape, so the document cannot drift between them - which
//! is what lets a consumer read the JSON instead of loading the plugin.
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

use acacia_scripting_core::field_tlv::AuthoredValue;
use acacia_scripting_core::{ScriptReferenceField, ScriptReferenceFieldRegistry};
use serde::{Deserialize, Serialize};

use crate::abi::{FieldKind, SCRIPT_ABI_REVISION};
use crate::access::AccessAxis;
use crate::registry::{
    DataTypeEntry, DeclaredLayoutClaim, NativeDataRegistry, NativeScriptRegistry, ScriptFieldInfo,
    ScriptTypeEntry,
};

/// The document schema this build renders and reads.
pub const SCRIPT_MANIFEST_JSON_SCHEMA: u32 = 1;

/// One image's complete script and data-type manifest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScriptManifestJson {
    /// The document schema ([`SCRIPT_MANIFEST_JSON_SCHEMA`]).
    pub schema: u32,
    /// The plugin ABI revision the records were validated against. Registration
    /// accepts one revision, so this is always [`SCRIPT_ABI_REVISION`]; it is
    /// written out so a stale document is recognisable as one.
    pub abi_revision: u32,
    /// Every registered script type, sorted by name then id.
    pub scripts: Vec<ScriptJson>,
    /// Every registered data-asset type, sorted by name then id.
    pub data: Vec<DataJson>,
}

/// One registered script type.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScriptJson {
    /// The derived `<crate>::<TypeIdent>` name.
    pub name: String,
    /// The script's id in the shared cross-language hash space.
    pub type_id: u64,
    /// The callback bits the script implements.
    pub callback_mask: u16,
    /// The authored execution order.
    pub execution_order: i32,
    /// `size_of` the script type (blob-column stride).
    pub size: usize,
    /// `align_of` the script type (blob-column alignment).
    pub align: usize,
    /// Components the script declares it reads.
    pub component_reads: Vec<String>,
    /// Components the script declares it writes.
    pub component_writes: Vec<String>,
    /// Resources the script declares it reads.
    pub resource_reads: Vec<String>,
    /// Resources the script declares it writes.
    pub resource_writes: Vec<String>,
    /// Event streams the script declares it reads.
    pub event_reads: Vec<String>,
    /// The authored `#[field]`s, in declaration order.
    pub fields: Vec<FieldJson>,
    /// The declared-access layout claims, sorted by axis then name.
    pub layout_claims: Vec<LayoutClaimJson>,
}

/// One registered data-asset type.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DataJson {
    /// The derived `<crate>::<TypeIdent>` name.
    pub name: String,
    /// The type's id in the shared cross-language hash space.
    pub type_id: u64,
    /// The asset catalog id the type is loaded under.
    pub catalog_id: String,
    /// `size_of` the data type.
    pub size: usize,
    /// `align_of` the data type.
    pub align: usize,
    /// The authored `#[field]`s, in declaration order.
    pub fields: Vec<FieldJson>,
}

/// One authored `#[field]`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FieldJson {
    /// The field's authored key (the struct member name).
    pub name: String,
    /// The field's kind ([`field_kind_name`]); the *element* kind for a list.
    pub kind: String,
    /// Whether the field holds a `Vec` of [`Self::kind`].
    pub list: bool,
    /// The referenced asset type's catalog name, present exactly for an asset
    /// reference field.
    pub asset_type: Option<String>,
    /// The field's `Default`-rendered value, or `None` when the record shipped
    /// no defaults blob.
    pub default: Option<serde_json::Value>,
}

/// One declared-access layout claim.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutClaimJson {
    /// The declared access name the claim attaches to.
    pub name: String,
    /// The access axis the name sits on ([`access_axis_name`]).
    pub axis: String,
    /// The producing image's `size_of` for the named type.
    pub size: usize,
    /// The producing image's `align_of` for the named type.
    pub align: usize,
}

impl ScriptManifestJson {
    /// Render two already-registered host tables.
    ///
    /// This is the ABI-side constructor: a caller that loaded a plugin registers
    /// the manifest it exports and hands the resulting tables here, so the
    /// document is rendered from records that passed the very same validation
    /// the in-graph path runs.
    pub fn from_registries(scripts: &NativeScriptRegistry, data: &NativeDataRegistry) -> Self {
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
        Self {
            schema: SCRIPT_MANIFEST_JSON_SCHEMA,
            abi_revision: SCRIPT_ABI_REVISION,
            scripts: script_entries,
            data: data_entries,
        }
    }

    /// Render the `#[script]` and `#[data]` types linked into *this* image.
    ///
    /// The in-graph constructor: it stages this binary's own record slices
    /// through the registries and renders them, with no plugin artifact and no
    /// dynamic loading anywhere in the path.
    #[cfg(feature = "plugin")]
    pub fn from_registry() -> Result<Self, crate::registry::RegistryError> {
        let mut scripts = NativeScriptRegistry::new();
        let mut data = NativeDataRegistry::new();
        crate::registry::register_linked_native(&mut scripts, &mut data, None)?;
        Ok(Self::from_registries(&scripts, &data))
    }

    /// The authored node-reference metadata this document declares.
    ///
    /// The same projection
    /// [`NativeScriptRegistry::script_reference_fields`](crate::registry::NativeScriptRegistry::script_reference_fields)
    /// takes off registered host tables, taken off the document instead: every
    /// `node_ref` field of every script, under the script's derived name. A
    /// consumer that reads the JSON therefore learns exactly what a consumer
    /// that loaded the plugin learned, and the differential over the two
    /// producers keeps proving the documents they render identical.
    ///
    /// The scripts are already sorted by name, so the registration order - and
    /// with it the message of a duplicate-name error - is the canonical one.
    pub fn script_reference_fields(&self) -> Result<ScriptReferenceFieldRegistry, String> {
        let node_ref = field_kind_name(FieldKind::NodeRef);
        let mut references = ScriptReferenceFieldRegistry::new();
        for script in &self.scripts {
            let fields = script
                .fields
                .iter()
                .filter(|field| field.kind == node_ref)
                .map(|field| ScriptReferenceField::direct(field.name.clone()))
                .collect();
            references.register_script(script.name.as_str(), fields)?;
        }
        Ok(references)
    }

    /// The canonical text of this document: sorted keys, stable member order,
    /// two-space indentation. Equality of two canonical strings is equality of
    /// the two manifests.
    pub fn to_canonical_json(&self) -> Result<String, serde_json::Error> {
        let value = serde_json::to_value(self)?;
        serde_json::to_string_pretty(&value)
    }
}

/// The stable document name of a [`FieldKind`].
pub fn field_kind_name(kind: FieldKind) -> &'static str {
    match kind {
        FieldKind::Bool => "bool",
        FieldKind::I8 => "i8",
        FieldKind::I16 => "i16",
        FieldKind::I32 => "i32",
        FieldKind::I64 => "i64",
        FieldKind::U8 => "u8",
        FieldKind::U16 => "u16",
        FieldKind::U32 => "u32",
        FieldKind::U64 => "u64",
        FieldKind::F32 => "f32",
        FieldKind::F64 => "f64",
        FieldKind::Char => "char",
        FieldKind::String => "string",
        FieldKind::Vec2 => "vec2",
        FieldKind::Vec3 => "vec3",
        FieldKind::Vec4 => "vec4",
        FieldKind::Quat => "quat",
        FieldKind::NodeRef => "node_ref",
        FieldKind::AssetRef => "asset_ref",
    }
}

/// The [`FieldKind`] a document's field kind name denotes: the inverse of
/// [`field_kind_name`], for a consumer that reads the document instead of the
/// records it was rendered from. An unknown name is `None` - a document from a
/// newer engine, which the reader reports rather than guesses at.
pub fn field_kind_from_name(name: &str) -> Option<FieldKind> {
    Some(match name {
        "bool" => FieldKind::Bool,
        "i8" => FieldKind::I8,
        "i16" => FieldKind::I16,
        "i32" => FieldKind::I32,
        "i64" => FieldKind::I64,
        "u8" => FieldKind::U8,
        "u16" => FieldKind::U16,
        "u32" => FieldKind::U32,
        "u64" => FieldKind::U64,
        "f32" => FieldKind::F32,
        "f64" => FieldKind::F64,
        "char" => FieldKind::Char,
        "string" => FieldKind::String,
        "vec2" => FieldKind::Vec2,
        "vec3" => FieldKind::Vec3,
        "vec4" => FieldKind::Vec4,
        "quat" => FieldKind::Quat,
        "node_ref" => FieldKind::NodeRef,
        "asset_ref" => FieldKind::AssetRef,
        _ => return None,
    })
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
    }
}

fn data_json(entry: &DataTypeEntry) -> DataJson {
    DataJson {
        name: entry.name().as_str().to_owned(),
        type_id: entry.type_id().0,
        catalog_id: entry.catalog_id(),
        size: entry.size(),
        align: entry.align(),
        fields: entry.fields().iter().map(field_json).collect(),
    }
}

fn field_json(field: &ScriptFieldInfo) -> FieldJson {
    FieldJson {
        name: field.name.clone(),
        kind: field_kind_name(field.kind).to_owned(),
        list: field.list,
        asset_type: field.asset_type.clone(),
        default: field.default.as_ref().map(authored_json),
    }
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
fn authored_json(value: &AuthoredValue) -> serde_json::Value {
    match value {
        AuthoredValue::Bool(value) => serde_json::Value::Bool(*value),
        AuthoredValue::Integer(value) => serde_json::Value::from(*value),
        AuthoredValue::Float(value) => serde_json::Number::from_f64(*value)
            .map(serde_json::Value::Number)
            .unwrap_or_else(|| serde_json::Value::String(value.to_string())),
        AuthoredValue::Str(value) | AuthoredValue::Datetime(value) => {
            serde_json::Value::String(value.clone())
        }
        AuthoredValue::Array(values) => {
            serde_json::Value::Array(values.iter().map(authored_json).collect())
        }
        AuthoredValue::Table(entries) => serde_json::Value::Object(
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

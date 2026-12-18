//! The canonical JSON manifest: what a script-bearing image publishes about its
//! own `#[script]` and `#[data]` types.
//!
//! This crate is the *document* and nothing else - the shapes, the field-kind
//! vocabulary, and the schema number a reader validates against. It depends on
//! serde alone, so reading a manifest costs a consumer no part of the script
//! runtime: the editor learns which Rust scripts a project has without linking
//! the ABI it would need to load one.
//!
//! The renderers live with the records they render. `acacia-script-rs` builds
//! this document from an image's registries, and the canonical ordering it
//! guarantees is documented there; a reader gets that ordering as a property of
//! every document it is handed.
//!
//! The text is rendered through [`serde_json::Value`], whose maps are ordered,
//! so a document's canonical text ([`ScriptManifestJson::to_canonical_json`])
//! has sorted object keys and equality of two canonical strings is equality of
//! the two manifests.

#![forbid(unsafe_code)]
#![cfg_attr(not(feature = "std"), no_std)]

#[cfg(feature = "json")]
extern crate alloc;

pub mod editor;

#[cfg(feature = "json")]
use alloc::{string::String, vec::Vec};
use serde::{Deserialize, Serialize};

/// The document schema this build renders and reads.
#[cfg(feature = "json")]
pub const SCRIPT_MANIFEST_JSON_SCHEMA: u32 = 0;

/// The supported revision of a native script image's ABI.
pub const SCRIPT_ABI_REVISION: u32 = 0;

/// One native `#[derive(ZoneOverride)]` schema declared by a linked crate.
#[cfg(feature = "json")]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZoneSchemaJson {
    /// The Cargo package name declaring the zone override.
    pub owner: String,
    /// Encoded `SettingSchema` bytes in Acacia's binary-value format.
    pub schema: Vec<u8>,
}

/// One image's complete script and data-type manifest.
#[cfg(feature = "json")]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScriptManifestJson {
    /// The document schema ([`SCRIPT_MANIFEST_JSON_SCHEMA`]).
    #[serde(deserialize_with = "deserialize_schema")]
    pub schema: u32,
    /// The plugin ABI revision the records were validated against. Registration
    /// accepts one revision, so this is always the rendering image's own; it is
    /// written out so a stale document is recognisable as one.
    #[serde(deserialize_with = "deserialize_abi_revision")]
    pub abi_revision: u32,
    /// Every registered script type, sorted by name then id.
    pub scripts: Vec<ScriptJson>,
    /// Every registered data-asset type, sorted by name then id.
    pub data: Vec<DataJson>,
    /// Every linked native zone override schema, sorted by owner then schema.
    pub zone_schemas: Vec<ZoneSchemaJson>,
}

#[cfg(feature = "json")]
fn deserialize_schema<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    deserialize_version(deserializer, "schema", SCRIPT_MANIFEST_JSON_SCHEMA)
}

#[cfg(feature = "json")]
fn deserialize_abi_revision<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    deserialize_version(deserializer, "ABI revision", SCRIPT_ABI_REVISION)
}

#[cfg(feature = "json")]
fn deserialize_version<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
    field: &str,
    expected: u32,
) -> Result<u32, D::Error> {
    let actual = u32::deserialize(deserializer)?;
    if actual != expected {
        return Err(serde::de::Error::custom(format_args!(
            "unsupported script manifest {field} {actual}; expected {expected}; rebuild native scripts"
        )));
    }
    Ok(actual)
}

/// One registered script type.
#[cfg(feature = "json")]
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
    /// The authored Add Component menu path, `Group/Name`; absent keeps the
    /// type name in the Scripting group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub menu: Option<String>,
    /// The authored order within the menu group: lower first.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub menu_order: i32,
    /// Whether the script is left out of the Add Component menu.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    pub hide_in_menu: bool,
    /// The authored documentation page, an absolute `http://` or `https://`
    /// URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help_url: Option<String>,
    /// An `EditorIcons` name or project asset path under `assets/`;
    /// absent uses the default script icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Whether a viewport click on a node under the script's node selects
    /// the script's node first.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    pub selection_base: bool,
    /// The names of the scripts and engine components the script requires on
    /// its entity, in declaration order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<String>,
    /// The script's former `<crate>::<Type>` names, which scenes may still
    /// store it under.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub former_names: Vec<String>,
}

#[cfg(feature = "json")]
fn is_zero(value: &i32) -> bool {
    *value == 0
}

/// One registered data-asset type.
#[cfg(feature = "json")]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DataJson {
    /// The canonical name: the derived `<crate>::<TypeIdent>`, or the dotted
    /// name `#[data(name)]` gives. Its last `.` segment is the asset header.
    pub name: String,
    /// The type's id in the shared cross-language hash space.
    pub type_id: u64,
    /// `size_of` the data type.
    pub size: usize,
    /// `align_of` the data type.
    pub align: usize,
    /// The authored `#[field]`s, in declaration order.
    pub fields: Vec<FieldJson>,
}

/// One authored `#[field]`.
#[cfg(feature = "json")]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FieldJson {
    /// The field's authored key (the struct member name).
    pub name: String,
    /// The field's kind ([`FieldKind`]); the *element* kind for a list or set,
    /// `table` for a dictionary. Kept as text rather than the enum, because the
    /// document is a contract other tools read: a kind this build does not know
    /// stays readable as itself instead of failing the whole document at parse
    /// time.
    pub kind: String,
    /// Whether the field holds one value of [`Self::kind`] or a collection;
    /// absent for one value.
    #[serde(default, skip_serializing_if = "FieldContainer::is_single")]
    pub container: FieldContainer,
    /// The referenced asset type's catalog name, present exactly for an asset
    /// reference field.
    pub asset_type: Option<String>,
    /// The field's `Default`-rendered value, or `None` when the record shipped
    /// no defaults blob.
    pub default: Option<serde_json::Value>,
    /// The field's inspector attributes, in the order written.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attributes: Vec<FieldAttributeJson>,
    /// The keys the field was authored under before, in the order an authored
    /// read tries them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub former_names: Vec<String>,
    /// A `table` field's members, in declaration order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<FieldJson>,
    /// An `enum` field's variant names, in declaration order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<String>,
}

/// The arity of one authored `#[field]`. A dictionary's [`FieldJson::fields`]
/// are its `Key` and `Value`; it is authored as an array of `{ Key, Value }`
/// rows.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldContainer {
    /// One value.
    #[default]
    Single = 0,
    /// An ordered list.
    List = 1,
    /// A set of distinct elements.
    Set = 2,
    /// A dictionary of distinct keys.
    Dictionary = 3,
}

impl FieldContainer {
    /// Whether this is one value rather than a collection.
    pub fn is_single(&self) -> bool {
        *self == Self::Single
    }
}

/// One inspector attribute of an authored `#[field]`, in the shape a C#
/// script's descriptor carries the matching field attribute: its descriptor
/// name and its arguments.
#[cfg(feature = "json")]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FieldAttributeJson {
    /// The attribute's descriptor name, such as `Range` or `Tooltip`.
    pub name: String,
    /// The attribute's arguments by name; null when it takes none.
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub arguments: serde_json::Value,
}

/// One declared-access layout claim.
#[cfg(feature = "json")]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutClaimJson {
    /// The declared access name the claim attaches to.
    pub name: String,
    /// The access axis the name sits on.
    pub axis: String,
    /// The producing image's `size_of` for the named type.
    pub size: usize,
    /// The producing image's `align_of` for the named type.
    pub align: usize,
}

#[cfg(feature = "json")]
impl ScriptManifestJson {
    /// The canonical text of this document: sorted keys, stable member order,
    /// two-space indentation. Equality of two canonical strings is equality of
    /// the two manifests.
    pub fn to_canonical_json(&self) -> Result<String, serde_json::Error> {
        let value = serde_json::to_value(self)?;
        serde_json::to_string_pretty(&value)
    }
}

/// The kinds a document's [`FieldJson::kind`] names.
///
/// The vocabulary travels with the document rather than with the ABI that
/// produced it: a consumer reading the JSON has to map a kind name back to
/// something typed, and it must be able to do that without the record types the
/// name was rendered from.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FieldKind {
    /// `bool`.
    Bool = 0,
    /// `i8`.
    I8 = 1,
    /// `i16`.
    I16 = 2,
    /// `i32`.
    I32 = 3,
    /// `i64`.
    I64 = 4,
    /// `u8`.
    U8 = 5,
    /// `u16`.
    U16 = 6,
    /// `u32`.
    U32 = 7,
    /// `u64`.
    U64 = 8,
    /// `f32`.
    F32 = 9,
    /// `f64`.
    F64 = 10,
    /// `char`.
    Char = 11,
    /// A UTF-8 string.
    String = 12,
    /// A two-component vector.
    Vec2 = 13,
    /// A three-component vector.
    Vec3 = 14,
    /// A four-component vector.
    Vec4 = 15,
    /// A quaternion.
    Quat = 16,
    /// A reference to another node.
    NodeRef = 17,
    /// A reference to an asset of the field's declared asset type.
    AssetRef = 18,
    /// A `#[serializable]` struct, its members in [`FieldJson::fields`].
    Table = 19,
    /// A `#[serializable]` unit enum, its members in [`FieldJson::variants`].
    Enum = 20,
}

impl FieldKind {
    /// Every kind, in the order the vocabulary is spelled.
    pub const ALL: [Self; 21] = [
        Self::Bool,
        Self::I8,
        Self::I16,
        Self::I32,
        Self::I64,
        Self::U8,
        Self::U16,
        Self::U32,
        Self::U64,
        Self::F32,
        Self::F64,
        Self::Char,
        Self::String,
        Self::Vec2,
        Self::Vec3,
        Self::Vec4,
        Self::Quat,
        Self::NodeRef,
        Self::AssetRef,
        Self::Table,
        Self::Enum,
    ];

    /// The stable document name of this kind.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bool => "bool",
            Self::I8 => "i8",
            Self::I16 => "i16",
            Self::I32 => "i32",
            Self::I64 => "i64",
            Self::U8 => "u8",
            Self::U16 => "u16",
            Self::U32 => "u32",
            Self::U64 => "u64",
            Self::F32 => "f32",
            Self::F64 => "f64",
            Self::Char => "char",
            Self::String => "string",
            Self::Vec2 => "vec2",
            Self::Vec3 => "vec3",
            Self::Vec4 => "vec4",
            Self::Quat => "quat",
            Self::NodeRef => "node_ref",
            Self::AssetRef => "asset_ref",
            Self::Table => "table",
            Self::Enum => "enum",
        }
    }

    /// The kind a document's field kind name denotes: the inverse of
    /// [`Self::as_str`]. An unknown name is `None` - a document from a newer
    /// engine, which the reader reports rather than guesses at.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }
}

#[cfg(all(test, feature = "json"))]
#[path = "tests/lib.rs"]
mod tests;

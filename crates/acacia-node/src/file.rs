mod fields;
pub mod metadata;
pub mod transforms;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;

use acacia_api_desc::{ComponentDescriptor, DescriptorError, DescriptorId, DescriptorKey, FieldId};
#[cfg(feature = "managed-scripting")]
use acacia_script_fields::{ReferenceId, ReferencePayload, ReferenceSchema, ReferenceTableError, ScriptReferenceTable};
use serde::de::{Error as DeError, MapAccess, Visitor};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use serde::ser::SerializeMap;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use serde::ser::{Error as SerError, SerializeStruct};
use serde::{Deserialize, Deserializer};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use serde::{Serialize, Serializer};
use uuid::Uuid;

pub(crate) use self::fields::StoredFields;
pub use self::fields::normalize_component_field_value;
use self::fields::{encode_component_fields, set_nested_value};
use self::metadata::{component_fields_without_metadata, component_table_enabled, validate_component_table_metadata};
#[cfg(feature = "dimension-2d")]
use self::transforms::TransformData2D;
#[cfg(feature = "dimension-3d")]
use self::transforms::TransformData3D;

pub const COMPONENT_FIELDS_FIELD: &str = "fields";
pub const COMPONENT_METADATA_TABLE: &str = "__acacia";
pub const COMPONENT_ENABLED_FIELD: &str = "enabled";
pub const MAX_SERIALIZED_REFERENCE_ID: u64 = i64::MAX as u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SerializedReferenceError {
    #[error("serialized reference type ID zero is invalid")]
    ZeroTypeId,
    #[error("serialized reference dynamic field name \"\" is empty")]
    EmptyDynamicFieldName,
    #[error("serialized reference RID zero is reserved for null")]
    ZeroRid,
    #[error("serialized reference RID {rid} exceeds the signed 64-bit wire range")]
    RidOutOfRange { rid: u64 },
    #[error("duplicate serialized reference RID {rid}")]
    DuplicateRid { rid: u64 },
}

#[derive(Debug, thiserror::Error)]
pub enum ComponentPayloadError {
    #[error("invalid component key: {0}")]
    InvalidComponentKey(#[source] DescriptorError),
    #[error("component key must be a descriptor id: {0}")]
    InvalidDescriptorId(#[source] uuid::Error),
    #[error("component payload must be a table")]
    PayloadMustBeTable,
    #[error("component fields must be a table")]
    FieldsMustBeTable,
    #[error("component payload must contain a fields table")]
    MissingFieldsTable,
    #[error("component payload is missing a stable fields table")]
    MissingStableFieldsTable,
    #[error("component payload contains unsupported keys: {}", .keys.join(", "))]
    UnsupportedKeys { keys: Vec<String> },
    #[error("component fields must be a table keyed by field id")]
    FieldsMustBeKeyedTable,
    #[error("{0}")]
    InvalidMetadata(&'static str),
    #[error("component '{component}' serialized value must be a table")]
    ComponentValueMustBeTable { component: String },
    #[error("component '{component}' field '{field}' must be a table")]
    FieldMustBeTable { component: String, field: String },
    #[error("component '{component}' serialized undeclared field '{field}'")]
    UndeclaredField { component: String, field: String },
    #[error("component '{component}' fields must be a table keyed by field id")]
    ComponentFieldsMustBeKeyedTable { component: String },
    #[error("component '{component}' field key must be a field id: {source}")]
    InvalidFieldId {
        component: String,
        #[source]
        source: uuid::Error,
    },
    #[error("component '{component}' does not declare field id {field_id}")]
    UndeclaredFieldId { component: String, field_id: FieldId },
    #[error("field path must not be empty")]
    EmptyFieldPath,
    #[error("field path segment '{segment}' is not a table")]
    FieldPathSegmentNotTable { segment: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(any(feature = "authoring", all(test, feature = "std")), derive(Serialize))]
#[serde(deny_unknown_fields)]
pub struct SerializedReferenceEntry {
    #[serde(with = "canonical_u64_string")]
    type_id: u64,
    fixed: Vec<u8>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    dynamic: BTreeMap<String, Vec<u8>>,
}

impl SerializedReferenceEntry {
    pub fn new(
        type_id: u64,
        fixed: Vec<u8>,
        dynamic: BTreeMap<String, Vec<u8>>,
    ) -> Result<Self, SerializedReferenceError> {
        let entry = Self {
            type_id,
            fixed,
            dynamic,
        };
        entry.validate()?;
        Ok(entry)
    }

    pub const fn type_id(&self) -> u64 {
        self.type_id
    }

    pub fn fixed(&self) -> &[u8] {
        &self.fixed
    }

    pub fn dynamic(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.dynamic
    }

    fn validate(&self) -> Result<(), SerializedReferenceError> {
        if self.type_id == 0 {
            return Err(SerializedReferenceError::ZeroTypeId);
        }
        if self.dynamic.keys().any(|name| name.is_empty()) {
            return Err(SerializedReferenceError::EmptyDynamicFieldName);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SerializedReferenceTable {
    entries: BTreeMap<u64, SerializedReferenceEntry>,
}

impl SerializedReferenceTable {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn entries(&self) -> impl ExactSizeIterator<Item = (u64, &SerializedReferenceEntry)> {
        self.entries.iter().map(|(rid, entry)| (*rid, entry))
    }

    pub fn get(&self, rid: u64) -> Option<&SerializedReferenceEntry> {
        self.entries.get(&rid)
    }

    pub fn insert(&mut self, rid: u64, entry: SerializedReferenceEntry) -> Result<(), SerializedReferenceError> {
        validate_serialized_rid(rid)?;
        entry.validate()?;
        if self.entries.contains_key(&rid) {
            return Err(SerializedReferenceError::DuplicateRid { rid });
        }
        self.entries.insert(rid, entry);
        Ok(())
    }

    #[cfg(feature = "managed-scripting")]
    pub fn from_script_reference_table(table: &ScriptReferenceTable) -> Result<Self, ReferenceTableError> {
        table.validate_graph()?;
        let mut serialized = Self::new();
        for (rid, entry) in table.iter() {
            serialized.entries.insert(
                rid.value(),
                SerializedReferenceEntry {
                    type_id: entry.concrete_type_id(),
                    fixed: entry.fixed().to_vec(),
                    dynamic: entry.dynamic().clone(),
                },
            );
        }
        Ok(serialized)
    }

    #[cfg(feature = "managed-scripting")]
    pub(crate) fn materialize(&self, schema: Arc<ReferenceSchema>) -> Result<ScriptReferenceTable, String> {
        let mut table = ScriptReferenceTable::new(schema.clone());
        let mut transaction = table.transaction();
        for (rid, entry) in self.entries() {
            let entry_error = |error: ReferenceTableError| format!("RID {rid}: {error}");
            let reference_id = ReferenceId::new(rid).map_err(entry_error)?;
            let (canonical_type_id, canonical_payload) = schema
                .canonicalize_reference_payload(
                    entry.type_id,
                    &ReferencePayload::new(entry.fixed.clone(), entry.dynamic.clone()),
                )
                .map_err(entry_error)?;
            transaction
                .insert_loaded(reference_id, canonical_type_id, canonical_payload)
                .map_err(entry_error)?;
        }
        transaction
            .commit()
            .map_err(|error| format!("reference table commit: {error}"))?;
        Ok(table)
    }
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
impl Serialize for SerializedReferenceTable {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(Some(self.entries.len()))?;
        for (rid, entry) in &self.entries {
            map.serialize_entry(&rid.to_string(), entry)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for SerializedReferenceTable {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct TableVisitor;

        impl<'de> Visitor<'de> for TableVisitor {
            type Value = SerializedReferenceTable;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a table keyed by canonical nonzero decimal reference IDs")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut table = SerializedReferenceTable::new();
                while let Some((key, entry)) = map.next_entry::<String, SerializedReferenceEntry>()? {
                    let rid = parse_canonical_u64(&key, MAX_SERIALIZED_REFERENCE_ID).map_err(A::Error::custom)?;
                    table.insert(rid, entry).map_err(A::Error::custom)?;
                }
                Ok(table)
            }
        }

        deserializer.deserialize_map(TableVisitor)
    }
}

fn validate_serialized_rid(rid: u64) -> Result<(), SerializedReferenceError> {
    if rid == 0 {
        return Err(SerializedReferenceError::ZeroRid);
    }
    if rid > MAX_SERIALIZED_REFERENCE_ID {
        return Err(SerializedReferenceError::RidOutOfRange { rid });
    }
    Ok(())
}

fn parse_canonical_u64(value: &str, maximum: u64) -> Result<u64, String> {
    let parsed = value
        .parse::<u64>()
        .map_err(|_| format!("{value:?} is not an unsigned decimal integer"))?;
    if parsed.to_string() != value {
        return Err(format!("{value:?} is not a canonical decimal integer"));
    }
    if parsed > maximum {
        return Err(format!("integer {parsed} exceeds maximum {maximum}"));
    }
    Ok(parsed)
}

mod canonical_u64_string {
    use alloc::string::String;
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    use serde::Serializer;
    use serde::{Deserialize, Deserializer};

    use super::parse_canonical_u64;

    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    pub fn serialize<S>(value: &u64, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&value.to_string())
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<u64, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        let parsed = parse_canonical_u64(&value, u64::MAX).map_err(serde::de::Error::custom)?;
        if parsed == 0 {
            return Err(serde::de::Error::custom("serialized reference type ID zero is invalid"));
        }
        Ok(parsed)
    }
}

/// The sole supported `.acacia` node-file format.
pub const NODE_FILE_FORMAT: u32 = 0;

/// The component on the root of a compiled UI document. The UI packages own
/// its payload and those of the elements under it, so none of them has a
/// descriptor in the node component registry.
pub const UI_DOCUMENT_COMPONENT: &str = "acacia.ui.Document";

/// Top-level node file structure mapping to the `.acacia` TOML format.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeFile {
    pub header: NodeHeader,
    pub nodes: Vec<NodeData>,
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeFileDocument {
    #[serde(rename = "node_file")]
    header: NodeHeader,
    #[serde(default, rename = "node")]
    nodes: Vec<NodeData>,
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
impl Serialize for NodeFile {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        crate::load::format::validate_node_file(self).map_err(S::Error::custom)?;
        let mut state = serializer.serialize_struct("NodeFile", 2)?;
        state.serialize_field("node_file", &self.header)?;
        state.serialize_field("node", &self.nodes)?;
        state.end()
    }
}

impl NodeFile {
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    pub(crate) fn deserialize_unvalidated(toml_str: &str) -> Result<Self, toml::de::Error> {
        let file: NodeFileDocument = toml::from_str(toml_str)?;
        Ok(Self {
            header: file.header,
            nodes: file.nodes,
        })
    }

    /// Whether the file is a compiled UI document, whose nodes are UI elements
    /// and not scene nodes.
    pub fn is_ui_document(&self) -> bool {
        self.nodes
            .iter()
            .any(|node| node.components.contains_key(UI_DOCUMENT_COMPONENT))
    }
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
impl<'de> Deserialize<'de> for NodeFile {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let file = NodeFileDocument::deserialize(deserializer)?;
        let file = Self {
            header: file.header,
            nodes: file.nodes,
        };
        crate::load::format::validate_node_file(&file).map_err(D::Error::custom)?;
        Ok(file)
    }
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
#[cfg_attr(any(feature = "authoring", all(test, feature = "std")), derive(Serialize))]
#[serde(deny_unknown_fields)]
pub struct NodeHeader {
    pub id: Uuid,
    pub name: String,
    pub format_version: u32,
    #[serde(default)]
    pub settings: NodeSettings,
}

#[derive(Deserialize, Debug, Clone, Default, PartialEq)]
#[cfg_attr(any(feature = "authoring", all(test, feature = "std")), derive(Serialize))]
pub struct NodeSettings {
    #[serde(flatten)]
    pub extra: acacia_binary::Table,
}

/// Per-node data in the node file.
///
/// **At most one transform key per node, driven by `dimension`**: a general
/// node carries neither `transform_3d` nor `transform_2d`; a 2D node carries
/// only `transform_2d`; a 3D node carries only `transform_3d` (emitted even at
/// identity). The pre-parse pass [`crate::load::validation::detect_transform_conflicts`]
/// rejects files where both tables explicitly appear on the same `[[node]]`
/// entry with [`crate::error::NodeError::ConflictingTransforms`], and the loader
/// rejects a transform key that disagrees with the `dimension` key.
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[cfg_attr(any(feature = "authoring", all(test, feature = "std")), derive(Serialize))]
#[serde(deny_unknown_fields)]
pub struct NodeData {
    pub id: Uuid,
    /// Shared rather than owned per node: the packed reader hands every node
    /// that carries the same name one refcount on a single string.
    pub name: Arc<str>,
    #[serde(default)]
    pub order: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<Uuid>,
    /// The node's dimension kind as authored: `"general"`, `"2d"`, or `"3d"`
    /// (lowercase). Required on every node. Held as the raw string so the loader
    /// can reject unknown values with a
    /// precise error rather than serde's generic one. The serializer emits this
    /// key on every node from the entity's authoritative dimension marker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimension: Option<Arc<str>>,
    /// The 3D transform table. `Some` for a 3D node (emitted even at identity),
    /// `None` for a general or 2D node so the serializer omits the
    /// `[node.transform_3d]` table entirely. The loader reads `dimension` and
    /// rejects a table that disagrees with it.
    #[cfg(feature = "dimension-3d")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transform_3d: Option<TransformData3D>,
    #[cfg(feature = "dimension-2d")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transform_2d: Option<TransformData2D>,
    #[serde(default, skip_serializing_if = "acacia_binary::Table::is_empty")]
    pub components: acacia_binary::Table,
    /// Per-script field values (e.g., `[node.scripts.MyGame.EnemyAI]` with named fields).
    /// Empty table omitted from TOML output.
    #[serde(default, skip_serializing_if = "acacia_binary::Table::is_empty")]
    pub scripts: acacia_binary::Table,
    #[serde(default, skip_serializing_if = "SerializedReferenceTable::is_empty")]
    pub refs: SerializedReferenceTable,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<Arc<str>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overrides: Option<acacia_binary::Table>,
}

impl NodeData {
    /// A general node, one with neither a 2D nor a 3D transform, named `name`
    /// and holding nothing else: no parent, components, scripts, references,
    /// instance or overrides. Set the rest with struct update syntax.
    ///
    /// The transform fields exist only with this crate's dimension features,
    /// so building a node here keeps a caller compiling whichever of them a
    /// build unifies on; naming those fields under the caller's own features
    /// breaks as soon as another crate in the build turns this crate's on.
    pub fn general(id: Uuid, name: impl Into<Arc<str>>) -> Self {
        Self {
            id,
            name: name.into(),
            order: 0,
            parent: None,
            dimension: Some(crate::NodeDimension::General.as_serialized_key().into()),
            #[cfg(feature = "dimension-3d")]
            transform_3d: None,
            #[cfg(feature = "dimension-2d")]
            transform_2d: None,
            components: Default::default(),
            scripts: Default::default(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DecodedComponentPayload {
    pub descriptor_id: DescriptorId,
    pub fields: acacia_binary::Value,
    pub enabled: bool,
}

pub fn component_storage_key(descriptor_id: DescriptorId) -> String {
    descriptor_id.to_string()
}

/// Derives the deterministic UUIDv5 for a node subasset fragment under `asset_id`.
pub fn stable_node_uuid(asset_id: acacia_core::AssetId, fragment: &str) -> Uuid {
    Uuid::new_v5(
        &Uuid::NAMESPACE_URL,
        alloc::format!("acacia://node/{asset_id}#{fragment}").as_bytes(),
    )
}

/// Encodes a component entry in the canonical packed `DescriptorId` / `FieldId` payload shape.
pub fn stable_component_payload(
    component_key: &str,
    fields: &[(&str, acacia_binary::Value)],
) -> Result<(String, acacia_binary::Value), ComponentPayloadError> {
    let key = DescriptorKey::new(component_key).map_err(ComponentPayloadError::InvalidComponentKey)?;
    let mut encoded_fields = acacia_binary::Table::new();
    for (field_path, value) in fields {
        encoded_fields.insert(
            FieldId::from_component_field(&key, field_path).to_string(),
            value.clone(),
        );
    }
    let mut payload = acacia_binary::Table::new();
    payload.insert(
        COMPONENT_FIELDS_FIELD.to_string(),
        acacia_binary::Value::Table(encoded_fields),
    );
    Ok((key.descriptor_id().to_string(), acacia_binary::Value::Table(payload)))
}

pub fn encode_component_payload(
    descriptor: &ComponentDescriptor,
    fields: acacia_binary::Value,
) -> Result<acacia_binary::Value, ComponentPayloadError> {
    let authored = fields.as_table().ok_or(ComponentPayloadError::FieldsMustBeTable)?;
    validate_component_table_metadata(authored).map_err(ComponentPayloadError::InvalidMetadata)?;
    let fields = encode_component_fields(
        descriptor,
        &acacia_binary::Value::Table(component_fields_without_metadata(authored)),
    )?;
    let mut table = acacia_binary::Table::new();
    if let Some(metadata) = authored.get(COMPONENT_METADATA_TABLE) {
        table.insert(COMPONENT_METADATA_TABLE.to_string(), metadata.clone());
    }
    table.insert(COMPONENT_FIELDS_FIELD.to_string(), acacia_binary::Value::Table(fields));
    Ok(acacia_binary::Value::Table(table))
}

pub fn try_decode_component_payload(
    component_key: &str,
    value: &acacia_binary::Value,
) -> Result<DecodedComponentPayload, ComponentPayloadError> {
    let descriptor_id = component_key
        .parse::<DescriptorId>()
        .map_err(ComponentPayloadError::InvalidDescriptorId)?;

    let Some(table) = value.as_table() else {
        return Err(ComponentPayloadError::PayloadMustBeTable);
    };

    let fields = table
        .get(COMPONENT_FIELDS_FIELD)
        .ok_or(ComponentPayloadError::MissingFieldsTable)?;
    let unknown_keys: Vec<String> = table
        .keys()
        .filter(|key| *key != COMPONENT_FIELDS_FIELD && *key != COMPONENT_METADATA_TABLE)
        .cloned()
        .collect();
    if !unknown_keys.is_empty() {
        return Err(ComponentPayloadError::UnsupportedKeys { keys: unknown_keys });
    }

    if fields.as_table().is_none() {
        return Err(ComponentPayloadError::FieldsMustBeKeyedTable);
    }

    validate_component_table_metadata(table).map_err(ComponentPayloadError::InvalidMetadata)?;
    Ok(DecodedComponentPayload {
        descriptor_id,
        enabled: component_table_enabled(table),
        fields: fields.clone(),
    })
}

pub fn decode_component_fields(
    descriptor: &ComponentDescriptor,
    fields: &acacia_binary::Value,
) -> Result<acacia_binary::Table, ComponentPayloadError> {
    decode_stored_fields(descriptor, &StoredFields::new(descriptor), fields)
}

/// [`decode_component_fields`] with the stored fields of `descriptor` at hand.
pub(crate) fn decode_stored_fields(
    descriptor: &ComponentDescriptor,
    stored: &StoredFields,
    fields: &acacia_binary::Value,
) -> Result<acacia_binary::Table, ComponentPayloadError> {
    let Some(stable_fields) = fields.as_table() else {
        return Err(ComponentPayloadError::ComponentFieldsMustBeKeyedTable {
            component: descriptor.name.clone(),
        });
    };

    let mut decoded = acacia_binary::Table::new();
    for (field_key, value) in stable_fields {
        let field_id = field_key
            .parse::<FieldId>()
            .map_err(|source| ComponentPayloadError::InvalidFieldId {
                component: descriptor.name.clone(),
                source,
            })?;
        let path = stored
            .path(field_id)
            .ok_or_else(|| ComponentPayloadError::UndeclaredFieldId {
                component: descriptor.name.clone(),
                field_id,
            })?;
        set_nested_value(&mut decoded, path, value.clone())?;
    }

    Ok(decoded)
}

pub fn set_component_field_value(
    payload: &mut acacia_binary::Value,
    field_id: FieldId,
    value: acacia_binary::Value,
) -> Result<(), ComponentPayloadError> {
    let table = payload
        .as_table_mut()
        .ok_or(ComponentPayloadError::PayloadMustBeTable)?;
    let fields = table
        .get_mut(COMPONENT_FIELDS_FIELD)
        .and_then(acacia_binary::Value::as_table_mut)
        .ok_or(ComponentPayloadError::MissingStableFieldsTable)?;
    fields.insert(field_id.to_string(), value);
    Ok(())
}

#[cfg(all(test, feature = "std"))]
#[path = "tests/file/mod.rs"]
mod serialized_reference_tests;

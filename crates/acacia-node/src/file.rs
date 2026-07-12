#[cfg(feature = "scripting")]
use std::collections::BTreeSet;
use std::collections::{BTreeMap, HashSet};
use std::fmt;

use acacia_api_desc::{ComponentDescriptor, DescriptorId, FieldDescriptor, FieldId, FieldType};
use serde::de::{Error as DeError, MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

#[cfg(feature = "scripting")]
use acacia_scripting_core::{
    ReferenceId, ReferencePayload, ReferenceSchema, ReferenceTableError, ScriptReferenceTable,
};

pub const COMPONENT_FIELDS_FIELD: &str = "fields";
pub const SCRIPT_METADATA_TABLE: &str = "__acacia";
pub const SCRIPT_ENABLED_FIELD: &str = "enabled";
pub const MAX_SERIALIZED_REFERENCE_ID: u64 = i64::MAX as u64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    ) -> Result<Self, String> {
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

    fn validate(&self) -> Result<(), String> {
        if self.type_id == 0 {
            return Err("serialized reference type ID zero is invalid".to_string());
        }
        if let Some(name) = self.dynamic.keys().find(|name| name.is_empty()) {
            return Err(format!(
                "serialized reference dynamic field name {name:?} is empty"
            ));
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

    pub fn insert(&mut self, rid: u64, entry: SerializedReferenceEntry) -> Result<(), String> {
        validate_serialized_rid(rid)?;
        entry.validate()?;
        if self.entries.contains_key(&rid) {
            return Err(format!("duplicate serialized reference RID {rid}"));
        }
        self.entries.insert(rid, entry);
        Ok(())
    }

    #[cfg(feature = "scripting")]
    pub fn from_script_reference_table(
        table: &ScriptReferenceTable,
    ) -> Result<Self, ReferenceTableError> {
        table.validate_graph()?;
        let mut serialized = Self::new();
        for (rid, entry) in table.iter() {
            serialized.entries.insert(
                rid.get(),
                SerializedReferenceEntry {
                    type_id: entry.concrete_type_id(),
                    fixed: entry.fixed().to_vec(),
                    dynamic: entry.dynamic().clone(),
                },
            );
        }
        Ok(serialized)
    }

    #[cfg(feature = "scripting")]
    pub(crate) fn materialize(
        &self,
        schema: std::sync::Arc<ReferenceSchema>,
    ) -> Result<(ScriptReferenceTable, Vec<(u64, u64)>), ReferenceTableError> {
        let mut dropped = BTreeSet::new();
        let mut dropped_entries = Vec::new();
        for (rid, entry) in self.entries() {
            if schema.reference_layout_id(entry.type_id).is_some() {
                continue;
            }
            dropped.insert(ReferenceId::new(rid)?);
            dropped_entries.push((rid, entry.type_id));
        }

        let mut table = ScriptReferenceTable::new(schema.clone());
        let mut transaction = table.transaction();
        for (rid, entry) in self.entries() {
            let reference_id = ReferenceId::new(rid)?;
            if dropped.contains(&reference_id) {
                continue;
            }
            let (canonical_type_id, canonical_payload) = schema.canonicalize_reference_payload(
                entry.type_id,
                &ReferencePayload::new(entry.fixed.clone(), entry.dynamic.clone()),
            )?;
            let payload = schema.remap_owner_payload_references(
                acacia_scripting_core::field_map::SerializedTypeOwnerKind::Reference,
                canonical_type_id,
                &canonical_payload,
                |target| {
                    Ok(if dropped.contains(&target) {
                        ReferenceId::NULL
                    } else {
                        target
                    })
                },
            )?;
            transaction.insert_loaded(reference_id, canonical_type_id, payload)?;
        }
        transaction.commit()?;
        Ok((table, dropped_entries))
    }
}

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
                while let Some((key, entry)) =
                    map.next_entry::<String, SerializedReferenceEntry>()?
                {
                    let rid = parse_canonical_u64(&key, MAX_SERIALIZED_REFERENCE_ID)
                        .map_err(A::Error::custom)?;
                    table.insert(rid, entry).map_err(A::Error::custom)?;
                }
                Ok(table)
            }
        }

        deserializer.deserialize_map(TableVisitor)
    }
}

fn validate_serialized_rid(rid: u64) -> Result<(), String> {
    if rid == 0 {
        return Err("serialized reference RID zero is reserved for null".to_string());
    }
    if rid > MAX_SERIALIZED_REFERENCE_ID {
        return Err(format!(
            "serialized reference RID {rid} exceeds the signed 64-bit wire range"
        ));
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
    use serde::{Deserialize, Deserializer, Serializer};

    use super::parse_canonical_u64;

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
            return Err(serde::de::Error::custom(
                "serialized reference type ID zero is invalid",
            ));
        }
        Ok(parsed)
    }
}

pub fn script_table_enabled(script: &toml::Table) -> bool {
    script
        .get(SCRIPT_METADATA_TABLE)
        .and_then(toml::Value::as_table)
        .and_then(|metadata| metadata.get(SCRIPT_ENABLED_FIELD))
        .and_then(toml::Value::as_bool)
        .unwrap_or(true)
}

pub fn set_script_table_enabled(script: &mut toml::Table, enabled: bool) {
    if enabled {
        if let Some(metadata) = script
            .get_mut(SCRIPT_METADATA_TABLE)
            .and_then(toml::Value::as_table_mut)
        {
            metadata.remove(SCRIPT_ENABLED_FIELD);
        }
        if script
            .get(SCRIPT_METADATA_TABLE)
            .and_then(toml::Value::as_table)
            .is_some_and(toml::Table::is_empty)
        {
            script.remove(SCRIPT_METADATA_TABLE);
        }
        return;
    }

    let metadata = script
        .entry(SCRIPT_METADATA_TABLE.to_string())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    let metadata = metadata
        .as_table_mut()
        .expect("reserved script metadata must stay a TOML table");
    metadata.insert(
        SCRIPT_ENABLED_FIELD.to_string(),
        toml::Value::Boolean(false),
    );
}

pub fn script_fields_without_metadata(script: &toml::Table) -> toml::Table {
    let mut fields = script.clone();
    fields.remove(SCRIPT_METADATA_TABLE);
    fields
}

/// Top-level node file structure mapping to the `.acacia` TOML format.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct NodeFile {
    #[serde(rename = "node_file")]
    pub header: NodeHeader,
    #[serde(default, rename = "node")]
    pub nodes: Vec<NodeData>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct NodeHeader {
    pub id: Uuid,
    pub name: String,
    pub format_version: u32,
    #[serde(default)]
    pub settings: NodeSettings,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct NodeSettings {
    #[serde(default = "default_ambient_color")]
    pub ambient_color: [f32; 3],
    #[serde(flatten)]
    pub extra: toml::Table,
}

impl Default for NodeSettings {
    fn default() -> Self {
        Self {
            ambient_color: default_ambient_color(),
            extra: toml::Table::new(),
        }
    }
}

fn default_ambient_color() -> [f32; 3] {
    [0.0, 0.0, 0.0]
}

/// Per-node data in the node file.
///
/// **At most one transform key per node, driven by `dimension`**: a general
/// node carries neither `transform_3d` nor `transform_2d`; a 2D node carries
/// only `transform_2d`; a 3D node carries only `transform_3d` (emitted even at
/// identity). The pre-parse pass [`crate::load::detect_transform_conflicts`]
/// rejects files where both tables explicitly appear on the same `[[node]]`
/// entry with [`crate::error::NodeError::ConflictingTransforms`], and the loader
/// rejects a transform key that disagrees with the `dimension` key.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct NodeData {
    pub id: Uuid,
    pub name: String,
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
    pub dimension: Option<String>,
    /// The 3D transform table. `Some` for a 3D node (emitted even at identity),
    /// `None` for a general or 2D node so the serializer omits the
    /// `[node.transform_3d]` table entirely. The loader reads `dimension` and
    /// rejects a table that disagrees with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transform_3d: Option<Transform3DData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transform_2d: Option<Transform2DData>,
    #[serde(default, skip_serializing_if = "toml::Table::is_empty")]
    pub components: toml::Table,
    /// Per-script field values (e.g., `[node.scripts.MyGame.EnemyAI]` with named fields).
    /// Empty table omitted from TOML output.
    #[serde(default, skip_serializing_if = "toml::Table::is_empty")]
    pub scripts: toml::Table,
    #[serde(default, skip_serializing_if = "SerializedReferenceTable::is_empty")]
    pub refs: SerializedReferenceTable,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overrides: Option<toml::Table>,
}

/// Transform data as stored in TOML.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Transform3DData {
    #[serde(default = "default_position")]
    pub position: [f32; 3],
    #[serde(default = "default_rotation")]
    pub rotation: [f32; 4],
    #[serde(default = "default_scale")]
    pub scale: [f32; 3],
}

impl Default for Transform3DData {
    fn default() -> Self {
        Self {
            position: default_position(),
            rotation: default_rotation(),
            scale: default_scale(),
        }
    }
}

fn default_position() -> [f32; 3] {
    [0.0, 0.0, 0.0]
}
fn default_rotation() -> [f32; 4] {
    [0.0, 0.0, 0.0, 1.0]
} // identity quaternion (x,y,z,w)
fn default_scale() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}

/// 2D transform data as stored in TOML. `[node.transform_2d]` table.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Transform2DData {
    #[serde(default = "default_position_2d")]
    pub position: [f32; 2],
    /// Rotation in radians (on the wire; Rust uses radians, C# wrappers convert to degrees).
    #[serde(default)]
    pub rotation: f32,
    #[serde(default = "default_scale_2d")]
    pub scale: [f32; 2],
}

impl Default for Transform2DData {
    fn default() -> Self {
        Self {
            position: default_position_2d(),
            rotation: 0.0,
            scale: default_scale_2d(),
        }
    }
}

fn default_position_2d() -> [f32; 2] {
    [0.0, 0.0]
}
fn default_scale_2d() -> [f32; 2] {
    [1.0, 1.0]
}

#[derive(Debug, Clone, PartialEq)]
pub struct DecodedComponentPayload {
    pub descriptor_id: DescriptorId,
    pub fields: toml::Value,
}

pub fn component_storage_key(descriptor_id: DescriptorId) -> String {
    descriptor_id.to_string()
}

pub fn encode_component_payload(
    descriptor: &ComponentDescriptor,
    fields: toml::Value,
) -> Result<toml::Value, String> {
    let fields = encode_component_fields(descriptor, &fields)?;
    let mut table = toml::Table::new();
    table.insert(
        COMPONENT_FIELDS_FIELD.to_string(),
        toml::Value::Table(fields),
    );
    Ok(toml::Value::Table(table))
}

pub fn try_decode_component_payload(
    component_key: &str,
    value: &toml::Value,
) -> Result<DecodedComponentPayload, String> {
    let descriptor_id = component_key
        .parse::<DescriptorId>()
        .map_err(|e| format!("component key must be a descriptor id: {e}"))?;

    let Some(table) = value.as_table() else {
        return Err("component payload must be a table".to_string());
    };

    let fields = if let Some(fields) = table.get(COMPONENT_FIELDS_FIELD) {
        let unknown_keys: Vec<&str> = table
            .keys()
            .filter_map(|key| (key != COMPONENT_FIELDS_FIELD).then_some(key.as_str()))
            .collect();
        if !unknown_keys.is_empty() {
            return Err(format!(
                "component payload contains unsupported keys: {}",
                unknown_keys.join(", ")
            ));
        }
        fields.clone()
    } else {
        toml::Value::Table(table.clone())
    };

    if fields.as_table().is_none() {
        return Err("component fields must be a table keyed by field id".to_string());
    }

    Ok(DecodedComponentPayload {
        descriptor_id,
        fields,
    })
}

pub fn decode_component_fields(
    descriptor: &ComponentDescriptor,
    fields: &toml::Value,
) -> Result<toml::Table, String> {
    let Some(stable_fields) = fields.as_table() else {
        return Err(format!(
            "component '{}' fields must be a table keyed by field id",
            descriptor.name
        ));
    };

    let mut decoded = toml::Table::new();
    for (field_key, value) in stable_fields {
        let field_id = field_key.parse::<FieldId>().map_err(|e| {
            format!(
                "component '{}' field key must be a field id: {e}",
                descriptor.name
            )
        })?;
        let path = field_path_by_id(descriptor, field_id).ok_or_else(|| {
            format!(
                "component '{}' does not declare field id {}",
                descriptor.name, field_id
            )
        })?;
        set_nested_value(&mut decoded, &path, value.clone())?;
    }

    Ok(decoded)
}

pub fn set_component_field_value(
    payload: &mut toml::Value,
    field_id: FieldId,
    value: toml::Value,
) -> Result<(), String> {
    let table = payload
        .as_table_mut()
        .ok_or_else(|| "component payload must be a table".to_string())?;
    let fields = table
        .get_mut(COMPONENT_FIELDS_FIELD)
        .and_then(toml::Value::as_table_mut)
        .ok_or_else(|| "component payload is missing a stable fields table".to_string())?;
    fields.insert(field_id.to_string(), value);
    Ok(())
}

fn encode_component_fields(
    descriptor: &ComponentDescriptor,
    fields: &toml::Value,
) -> Result<toml::Table, String> {
    let Some(table) = fields.as_table() else {
        return Err(format!(
            "component '{}' serialized value must be a table",
            descriptor.name
        ));
    };

    let mut encoded = toml::Table::new();
    encode_field_table(
        descriptor,
        &descriptor.fields,
        Vec::new(),
        table,
        &mut encoded,
    )?;
    Ok(encoded)
}

#[cfg(test)]
mod serialized_reference_tests {
    use super::*;

    fn entry(type_id: u64, fixed: Vec<u8>) -> SerializedReferenceEntry {
        let mut dynamic = BTreeMap::new();
        dynamic.insert("Zeta".to_string(), vec![9, 8]);
        dynamic.insert("Alpha".to_string(), vec![1, 2, 3]);
        SerializedReferenceEntry::new(type_id, fixed, dynamic).unwrap()
    }

    #[test]
    fn toml_reference_table_round_trips_null_sharing_and_cycle_payloads() {
        let mut refs = SerializedReferenceTable::new();
        let mut first = Vec::new();
        first.extend_from_slice(&2u64.to_le_bytes());
        first.extend_from_slice(&2u64.to_le_bytes());
        first.extend_from_slice(&0u64.to_le_bytes());
        refs.insert(1, entry(u64::MAX, first)).unwrap();
        refs.insert(2, entry(7, 1u64.to_le_bytes().to_vec()))
            .unwrap();

        let encoded = toml::to_string(&refs).unwrap();
        let decoded: SerializedReferenceTable = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded, refs);
        assert!(encoded.find("[1]").unwrap() < encoded.find("[2]").unwrap());
        assert!(encoded.find("Alpha").unwrap() < encoded.find("Zeta").unwrap());
        assert!(encoded.contains(&format!("type_id = {:?}", u64::MAX.to_string())));
    }

    #[test]
    fn toml_reference_table_rejects_noncanonical_or_out_of_range_rids_and_missing_types() {
        for source in [
            "[0]\ntype_id = \"1\"\nfixed = []\n",
            "[01]\ntype_id = \"1\"\nfixed = []\n",
            "[9223372036854775808]\ntype_id = \"1\"\nfixed = []\n",
            "[1]\ntype_id = \"0\"\nfixed = []\n",
        ] {
            assert!(toml::from_str::<SerializedReferenceTable>(source).is_err());
        }
    }

    #[test]
    fn node_text_format_stays_v1_and_omits_empty_refs() {
        let node = NodeData {
            id: Uuid::from_u128(2),
            name: "Root".to_string(),
            order: 0,
            parent: None,
            dimension: Some("general".to_string()),
            transform_3d: None,
            transform_2d: None,
            components: toml::Table::new(),
            scripts: toml::Table::new(),
            refs: SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
        };
        let file = NodeFile {
            header: NodeHeader {
                id: Uuid::from_u128(1),
                name: "v1".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![node],
        };
        let encoded = toml::to_string(&file).unwrap();
        assert!(encoded.contains("format_version = 1"));
        assert!(!encoded.contains("refs"));
    }

    #[test]
    fn node_text_v1_round_trips_an_optional_reference_table() {
        let mut refs = SerializedReferenceTable::new();
        refs.insert(1, entry(9, 0u64.to_le_bytes().to_vec()))
            .unwrap();
        let file = NodeFile {
            header: NodeHeader {
                id: Uuid::from_u128(1),
                name: "v1 refs".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: Uuid::from_u128(2),
                name: "Root".to_string(),
                order: 0,
                parent: None,
                dimension: Some("general".to_string()),
                transform_3d: None,
                transform_2d: None,
                components: toml::Table::new(),
                scripts: toml::Table::new(),
                refs,
                instance: None,
                overrides: None,
            }],
        };
        let encoded = toml::to_string(&file).unwrap();
        assert!(encoded.contains("[node.refs.1]"));
        assert_eq!(toml::from_str::<NodeFile>(&encoded).unwrap(), file);
    }
}

fn encode_field_table(
    descriptor: &ComponentDescriptor,
    field_descriptors: &[FieldDescriptor],
    prefix: Vec<String>,
    table: &toml::Table,
    encoded: &mut toml::Table,
) -> Result<(), String> {
    let mut declared = HashSet::new();
    for field in field_descriptors {
        declared.insert(field.name.as_str());
        if !field.visibility.serializable {
            continue;
        }

        let Some(value) = table.get(&field.name) else {
            continue;
        };
        let mut path = prefix.clone();
        path.push(field.name.clone());

        match &field.ty {
            FieldType::Table { fields } => {
                let Some(child_table) = value.as_table() else {
                    return Err(format!(
                        "component '{}' field '{}' must be a table",
                        descriptor.name,
                        path.join(".")
                    ));
                };
                encode_field_table(descriptor, fields, path, child_table, encoded)?;
            }
            _ => {
                let field_id = FieldId::from_component_field(&descriptor.key, &path.join("."));
                encoded.insert(field_id.to_string(), value.clone());
            }
        }
    }

    for key in table.keys() {
        if !declared.contains(key.as_str()) {
            let path = if prefix.is_empty() {
                key.clone()
            } else {
                format!("{}.{}", prefix.join("."), key)
            };
            return Err(format!(
                "component '{}' serialized undeclared field '{}'",
                descriptor.name, path
            ));
        }
    }

    Ok(())
}

fn field_path_by_id(descriptor: &ComponentDescriptor, field_id: FieldId) -> Option<Vec<String>> {
    field_path_by_id_inner(&descriptor.key, &descriptor.fields, Vec::new(), field_id)
}

fn field_path_by_id_inner(
    component_key: &acacia_api_desc::DescriptorKey,
    fields: &[FieldDescriptor],
    prefix: Vec<String>,
    field_id: FieldId,
) -> Option<Vec<String>> {
    for field in fields {
        if !field.visibility.serializable {
            continue;
        }

        let mut path = prefix.clone();
        path.push(field.name.clone());
        if FieldId::from_component_field(component_key, &path.join(".")) == field_id {
            return Some(path);
        }
        if let FieldType::Table { fields } = &field.ty {
            if let Some(found) = field_path_by_id_inner(component_key, fields, path, field_id) {
                return Some(found);
            }
        }
    }
    None
}

fn set_nested_value(
    table: &mut toml::Table,
    path: &[String],
    value: toml::Value,
) -> Result<(), String> {
    let (last, parents) = path
        .split_last()
        .ok_or_else(|| "field path must not be empty".to_string())?;
    let mut current = table;
    for segment in parents {
        let entry = current
            .entry(segment.clone())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        current = entry
            .as_table_mut()
            .ok_or_else(|| format!("field path segment '{}' is not a table", segment))?;
    }
    current.insert(last.clone(), value);
    Ok(())
}

use std::collections::HashSet;

use acacia_api_desc::{ComponentDescriptor, DescriptorId, FieldDescriptor, FieldId, FieldType};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const COMPONENT_FIELDS_FIELD: &str = "fields";
pub const SCRIPT_METADATA_TABLE: &str = "__acacia";
pub const SCRIPT_ENABLED_FIELD: &str = "enabled";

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

use std::path::Path;

use acacia_api_desc::{
    DescriptorKey, DescriptorRef, DescriptorValue, FieldDescriptor, FieldType, FieldVisibility,
};
use acacia_script_rs::{FieldKind, NativeDataRegistry, NativeScriptRegistry, ScriptFieldInfo};
use acacia_scripting_core::field_tlv::AuthoredValue;
use serde::Serialize;

const SCHEMA_VERSION: u32 = 1;
pub(super) const FILE_NAME: &str = "native_behavior_manifest.json";
pub(super) const DATA_FILE_NAME: &str = "native_data_manifest.json";

#[derive(Serialize)]
#[serde(deny_unknown_fields)]
struct NativeBehaviorManifest {
    #[serde(rename = "schemaVersion")]
    schema_version: u32,
    behaviors: Vec<NativeBehaviorEntry>,
}

#[derive(Serialize)]
#[serde(deny_unknown_fields)]
struct NativeBehaviorEntry {
    #[serde(rename = "fullName")]
    full_name: String,
    name: String,
    #[serde(rename = "typeId")]
    type_id: u64,
    #[serde(rename = "callbackMask")]
    callback_mask: u16,
    dimension: String,
    fields: Vec<FieldDescriptor>,
}

#[derive(Serialize)]
#[serde(deny_unknown_fields)]
struct NativeDataManifest {
    #[serde(rename = "schemaVersion")]
    schema_version: u32,
    types: Vec<NativeDataEntry>,
}

#[derive(Serialize)]
#[serde(deny_unknown_fields)]
struct NativeDataEntry {
    #[serde(rename = "fullName")]
    full_name: String,
    name: String,
    #[serde(rename = "typeId")]
    type_id: u64,
    #[serde(rename = "catalogId")]
    catalog_id: String,
    fields: Vec<FieldDescriptor>,
}

pub(super) fn write_behavior(
    registry: &NativeScriptRegistry,
    scripts_dir: &Path,
) -> Result<(), String> {
    let mut behaviors = registry
        .iter()
        .map(|entry| {
            let full_name = entry.name().as_str().to_owned();
            let name = short_name(&full_name);
            let fields = descriptor_fields(entry.fields());
            Ok(NativeBehaviorEntry {
                full_name,
                name,
                type_id: entry.type_id().0,
                callback_mask: entry.callback_mask().0,
                dimension: "general".to_owned(),
                fields,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    behaviors.sort_by(|left, right| {
        left.full_name
            .cmp(&right.full_name)
            .then(left.type_id.cmp(&right.type_id))
    });
    let manifest = NativeBehaviorManifest {
        schema_version: SCHEMA_VERSION,
        behaviors,
    };
    let json = serde_json::to_string_pretty(&manifest)
        .map_err(|error| format!("serialize native behavior manifest: {error}"))?;
    std::fs::create_dir_all(scripts_dir).map_err(|error| {
        format!(
            "create native behavior manifest directory {}: {error}",
            scripts_dir.display()
        )
    })?;
    let path = scripts_dir.join(FILE_NAME);
    std::fs::write(&path, json)
        .map_err(|error| format!("write native behavior manifest {}: {error}", path.display()))
}

pub(super) fn write_data(registry: &NativeDataRegistry, scripts_dir: &Path) -> Result<(), String> {
    let mut types = registry
        .iter()
        .map(|entry| {
            let full_name = entry.name().as_str().to_owned();
            NativeDataEntry {
                name: short_name(&full_name),
                full_name,
                type_id: entry.type_id().0,
                catalog_id: entry.catalog_id(),
                fields: descriptor_fields(entry.fields()),
            }
        })
        .collect::<Vec<_>>();
    types.sort_by(|left, right| {
        left.full_name
            .cmp(&right.full_name)
            .then(left.type_id.cmp(&right.type_id))
    });
    let manifest = NativeDataManifest {
        schema_version: SCHEMA_VERSION,
        types,
    };
    let json = serde_json::to_string_pretty(&manifest)
        .map_err(|error| format!("serialize native data manifest: {error}"))?;
    std::fs::create_dir_all(scripts_dir).map_err(|error| {
        format!(
            "create native data manifest directory {}: {error}",
            scripts_dir.display()
        )
    })?;
    let path = scripts_dir.join(DATA_FILE_NAME);
    std::fs::write(&path, json)
        .map_err(|error| format!("write native data manifest {}: {error}", path.display()))
}

fn short_name(full_name: &str) -> String {
    full_name
        .rsplit("::")
        .next()
        .unwrap_or(full_name)
        .to_owned()
}

fn descriptor_fields(fields: &[ScriptFieldInfo]) -> Vec<FieldDescriptor> {
    fields
        .iter()
        .map(|field| FieldDescriptor {
            name: field.name.clone(),
            display_name: field.name.clone(),
            ty: descriptor_field_type(field.kind, field.list, field.asset_type.as_deref()),
            default_value: field.default.as_ref().map(descriptor_value_for),
            attributes: Vec::new(),
            visibility: FieldVisibility::default(),
        })
        .collect()
}

/// The editor-facing type of one registered `#[field]`. A list field records its
/// *element* kind in `kind` and sets `list`, so the array wrapper is rebuilt here
/// rather than carried across the ABI as a distinct kind.
fn descriptor_field_type(kind: FieldKind, list: bool, asset_type: Option<&str>) -> FieldType {
    let element = field_type_for(kind, asset_type);
    if list {
        FieldType::Array {
            element: Box::new(element),
        }
    } else {
        element
    }
}

/// The `Default`-rendered value the plugin exported for a field, in the shape the
/// editor's descriptors carry.
///
/// The registry already decoded and validated the defaults blob against each
/// field's kind, so this is a pure shape translation: the editor shows a
/// freshly-added script's real defaults instead of zeroes, without the editor
/// ever calling a serializer inside the game plugin.
fn descriptor_value_for(value: &AuthoredValue) -> DescriptorValue {
    DescriptorValue(json_value_for(value))
}

fn json_value_for(value: &AuthoredValue) -> serde_json::Value {
    match value {
        AuthoredValue::Bool(value) => serde_json::Value::Bool(*value),
        AuthoredValue::Integer(value) => serde_json::Value::from(*value),
        AuthoredValue::Float(value) => serde_json::Number::from_f64(*value)
            .map(serde_json::Value::Number)
            // A non-finite default has no JSON number; the authored text keeps it
            // readable rather than silently becoming null.
            .unwrap_or_else(|| serde_json::Value::String(value.to_string())),
        AuthoredValue::Str(value) | AuthoredValue::Datetime(value) => {
            serde_json::Value::String(value.clone())
        }
        AuthoredValue::Array(values) => {
            serde_json::Value::Array(values.iter().map(json_value_for).collect())
        }
        AuthoredValue::Table(entries) => serde_json::Value::Object(
            entries
                .iter()
                .map(|(key, value)| (key.clone(), json_value_for(value)))
                .collect(),
        ),
    }
}

fn field_type_for(kind: FieldKind, asset_type: Option<&str>) -> FieldType {
    match kind {
        FieldKind::Bool => FieldType::Bool,
        FieldKind::I8 | FieldKind::I16 | FieldKind::I32 => FieldType::I32,
        FieldKind::I64 => FieldType::I64,
        FieldKind::U8 | FieldKind::U16 | FieldKind::U32 => FieldType::U32,
        FieldKind::U64 => FieldType::U64,
        FieldKind::F32 => FieldType::F32,
        FieldKind::F64 => FieldType::F64,
        FieldKind::Char | FieldKind::String => FieldType::String,
        FieldKind::Vec2 => FieldType::Vec2,
        FieldKind::Vec3 => FieldType::Vec3,
        FieldKind::Vec4 => FieldType::Vec4,
        FieldKind::Quat => FieldType::Quat,
        FieldKind::NodeRef => FieldType::EntityRef,
        FieldKind::AssetRef => {
            let name = asset_type.expect("registered AssetRef fields carry an asset type");
            FieldType::AssetRef {
                asset_type: Some(DescriptorRef::new(
                    DescriptorKey::new(name)
                        .expect("registered asset type names are valid descriptor keys"),
                )),
            }
        }
    }
}

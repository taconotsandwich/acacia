//! Rendering the editor's two native manifests.
//!
//! Both producers end here. Play mode loads a project's plugin dylibs and hands
//! over the host tables they registered; the pre-play refresh reads the JSON
//! manifest each plugin's own image published and hands over that document
//! instead. The entry shapes below are the only rendering, so the two paths
//! cannot write different files for the same plugin.
//!
//! Only the registry half needs the script ABI, so it is the half that carries
//! the `native-play` gate. The document half is what an ordinary editor build
//! has.

use std::path::Path;

use acacia_api_desc::{
    DescriptorKey, DescriptorRef, DescriptorValue, FieldDescriptor, FieldType, FieldVisibility,
};
use acacia_script_manifest::{DataJson, FieldJson, FieldKind, ScriptJson, ScriptManifestJson};
#[cfg(feature = "native-play")]
use acacia_script_rs::{
    DataTypeEntry, NativeDataRegistry, NativeScriptRegistry, ScriptFieldInfo, ScriptTypeEntry,
};
#[cfg(feature = "native-play")]
use acacia_scripting_core::field_tlv::AuthoredValue;
use serde::Serialize;

const SCHEMA_VERSION: u32 = 1;
/// Rust scripts carry no authored dimension; the editor's manifest spells that
/// as the general one.
const DIMENSION: &str = "general";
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

#[cfg(feature = "native-play")]
pub(super) fn write_behavior(
    registry: &NativeScriptRegistry,
    scripts_dir: &Path,
) -> Result<(), String> {
    write_behavior_manifest(
        registry.iter().map(registry_behavior).collect(),
        scripts_dir,
    )
}

#[cfg(feature = "native-play")]
pub(super) fn write_data(registry: &NativeDataRegistry, scripts_dir: &Path) -> Result<(), String> {
    write_data_manifest(registry.iter().map(registry_data).collect(), scripts_dir)
}

/// Write both manifests from the script manifests `documents` publish.
///
/// The documents arrive one per plugin and each is already sorted; the editor's
/// manifests are one list apiece, so the entries are pooled and sorted again by
/// the same key the registry path uses. A project's plugins therefore render
/// exactly as they render when a play session has them all loaded at once.
pub(super) fn write_documents(
    documents: &[ScriptManifestJson],
    scripts_dir: &Path,
) -> Result<(), String> {
    let behaviors = documents
        .iter()
        .flat_map(|document| document.scripts.iter())
        .map(document_behavior)
        .collect::<Result<Vec<_>, String>>()?;
    write_behavior_manifest(behaviors, scripts_dir)?;
    let types = documents
        .iter()
        .flat_map(|document| document.data.iter())
        .map(document_data)
        .collect::<Result<Vec<_>, String>>()?;
    write_data_manifest(types, scripts_dir)
}

fn write_behavior_manifest(
    mut behaviors: Vec<NativeBehaviorEntry>,
    scripts_dir: &Path,
) -> Result<(), String> {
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

fn write_data_manifest(mut types: Vec<NativeDataEntry>, scripts_dir: &Path) -> Result<(), String> {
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

#[cfg(feature = "native-play")]
fn registry_behavior(entry: &ScriptTypeEntry) -> NativeBehaviorEntry {
    let full_name = entry.name().as_str().to_owned();
    NativeBehaviorEntry {
        name: short_name(&full_name),
        full_name,
        type_id: entry.type_id().0,
        callback_mask: entry.callback_mask().0,
        dimension: DIMENSION.to_owned(),
        fields: descriptor_fields(entry.fields()),
    }
}

#[cfg(feature = "native-play")]
fn registry_data(entry: &DataTypeEntry) -> NativeDataEntry {
    let full_name = entry.name().as_str().to_owned();
    NativeDataEntry {
        name: short_name(&full_name),
        full_name,
        type_id: entry.type_id().0,
        catalog_id: entry.catalog_id(),
        fields: descriptor_fields(entry.fields()),
    }
}

fn document_behavior(script: &ScriptJson) -> Result<NativeBehaviorEntry, String> {
    let fields = document_fields(&script.fields, &script.name)?;
    let full_name = script.name.clone();
    Ok(NativeBehaviorEntry {
        name: short_name(&full_name),
        full_name,
        type_id: script.type_id,
        callback_mask: script.callback_mask,
        dimension: DIMENSION.to_owned(),
        fields,
    })
}

fn document_data(data: &DataJson) -> Result<NativeDataEntry, String> {
    let fields = document_fields(&data.fields, &data.name)?;
    let full_name = data.name.clone();
    Ok(NativeDataEntry {
        name: short_name(&full_name),
        full_name,
        type_id: data.type_id,
        catalog_id: data.catalog_id.clone(),
        fields,
    })
}

fn short_name(full_name: &str) -> String {
    full_name
        .rsplit("::")
        .next()
        .unwrap_or(full_name)
        .to_owned()
}

#[cfg(feature = "native-play")]
fn descriptor_fields(fields: &[ScriptFieldInfo]) -> Vec<FieldDescriptor> {
    fields
        .iter()
        .map(|field| FieldDescriptor {
            name: field.name.clone(),
            display_name: field.name.clone(),
            // Registration already validated the asset type of every reference
            // field, so this side has nothing left to report.
            ty: field_type_for(
                acacia_script_rs::field_kind_json(field.kind),
                field.list,
                field.asset_type.as_deref(),
            )
            .expect("a registered field carries a valid asset type"),
            default_value: field.default.as_ref().map(descriptor_value_for),
            attributes: Vec::new(),
            visibility: FieldVisibility::default(),
        })
        .collect()
}

/// The same fields taken off a published document. Nothing here is trusted the
/// way a registered record is: an unreadable field names its owner and fails the
/// refresh rather than reaching the inspector as a wrong type.
fn document_fields(fields: &[FieldJson], owner: &str) -> Result<Vec<FieldDescriptor>, String> {
    fields
        .iter()
        .map(|field| {
            let kind = FieldKind::from_name(&field.kind).ok_or_else(|| {
                format!(
                    "{owner}.{}: unknown field kind '{}'",
                    field.name, field.kind
                )
            })?;
            let ty = field_type_for(kind, field.list, field.asset_type.as_deref())
                .map_err(|error| format!("{owner}.{}: {error}", field.name))?;
            Ok(FieldDescriptor {
                name: field.name.clone(),
                display_name: field.name.clone(),
                // The document renders a field default with the very function
                // `descriptor_value_for` uses, so it needs no translation.
                default_value: field.default.clone().map(DescriptorValue),
                ty,
                attributes: Vec::new(),
                visibility: FieldVisibility::default(),
            })
        })
        .collect()
}

/// The `Default`-rendered value the plugin exported for a field, in the shape the
/// editor's descriptors carry.
///
/// The registry already decoded and validated the defaults blob against each
/// field's kind, so this is a pure shape translation: the editor shows a
/// freshly-added script's real defaults instead of zeroes, without the editor
/// ever calling a serializer inside the game plugin.
#[cfg(feature = "native-play")]
fn descriptor_value_for(value: &AuthoredValue) -> DescriptorValue {
    DescriptorValue(json_value_for(value))
}

#[cfg(feature = "native-play")]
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

/// The editor-facing type of one `#[field]`. A list field records its *element*
/// kind and sets `list`, so the array wrapper is rebuilt here rather than
/// carried as a distinct kind by either producer.
fn field_type_for(
    kind: FieldKind,
    list: bool,
    asset_type: Option<&str>,
) -> Result<FieldType, String> {
    let element = match kind {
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
            let name = asset_type
                .ok_or_else(|| "an asset reference field names no asset type".to_owned())?;
            let key = DescriptorKey::new(name)
                .map_err(|error| format!("asset type '{name}' is not a descriptor key: {error}"))?;
            FieldType::AssetRef {
                asset_type: Some(DescriptorRef::new(key)),
            }
        }
    };
    Ok(if list {
        FieldType::Array {
            element: Box::new(element),
        }
    } else {
        element
    })
}

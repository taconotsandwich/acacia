use std::path::Path;

use acacia_api_desc::{FieldDescriptor, FieldType, FieldVisibility};
use acacia_script_rs::{FieldKind, NativeScriptRegistry};
use serde::Serialize;

const SCHEMA_VERSION: u32 = 1;
const FILE_NAME: &str = "native_behavior_manifest.json";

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
    callback_mask: u8,
    dimension: String,
    fields: Vec<FieldDescriptor>,
}

pub(super) fn write(registry: &NativeScriptRegistry, scripts_dir: &Path) -> Result<(), String> {
    let mut behaviors = registry
        .iter()
        .map(|entry| {
            let full_name = entry.name().as_str().to_owned();
            let name = full_name
                .rsplit("::")
                .next()
                .unwrap_or(full_name.as_str())
                .to_owned();
            let fields = entry
                .fields()
                .iter()
                .map(|field| {
                    FieldDescriptor {
                        name: field.name.clone(),
                        display_name: field.name.clone(),
                        ty: field_type_for(field.kind),
                        // Absence is the exact Rust semantic: runtime constructs
                        // `T::default()` and overlays only explicitly authored
                        // fields. The editor must not execute a serializer inside
                        // the game plugin merely to materialize those defaults.
                        default_value: None,
                        attributes: Vec::new(),
                        visibility: FieldVisibility::default(),
                    }
                })
                .collect();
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

fn field_type_for(kind: FieldKind) -> FieldType {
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
        FieldKind::AssetRef => FieldType::AssetRef { asset_type: None },
    }
}

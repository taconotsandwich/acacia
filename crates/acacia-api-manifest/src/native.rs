//! Native (Rust) script behavior and data manifests exchanged between the
//! script manifest generator and the editor.

use acacia_api_desc::{ComponentDescriptor, FieldDescriptor};
use serde::{Deserialize, Serialize};

/// Behavior manifest filename written in `builds/editor/debug/scripts-native`.
pub const NATIVE_BEHAVIOR_MANIFEST_FILE: &str = "native_behavior_manifest.json";

/// Data-asset manifest filename written in `builds/editor/debug/scripts-native`.
pub const NATIVE_DATA_MANIFEST_FILE: &str = "native_data_manifest.json";

/// Current schema version for both native script manifests.
pub const NATIVE_MANIFEST_SCHEMA_V1: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeBehaviorManifest {
    pub schema_version: u32,
    pub behaviors: Vec<NativeBehaviorEntry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeBehaviorEntry {
    pub full_name: String,
    pub name: String,
    pub type_id: u64,
    pub callback_mask: u16,
    /// The script's former `<crate>::<Type>` names; omitted when it has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub former_names: Vec<String>,
    /// The script's whole component descriptor, matching the C# descriptor
    /// manifest shape: presentation, classification, dimension, and fields.
    pub descriptor: ComponentDescriptor,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeDataManifest {
    pub schema_version: u32,
    pub types: Vec<NativeDataEntry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeDataEntry {
    pub full_name: String,
    pub name: String,
    pub type_id: u64,
    pub fields: Vec<FieldDescriptor>,
}

//! Canonical machine-readable API and component descriptors.
//!
//! This crate is the shared descriptor spine for Rust runtime components,
//! generated C# script descriptors, scene serialization, editor inspectors, and
//! binding generation. ECS storage IDs remain transient; descriptor IDs are
//! stable UUIDv5 values derived from canonical keys.

use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

const DESCRIPTOR_URI_PREFIX: &str = "acacia://descriptor/";

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, thiserror::Error)]
pub enum DescriptorError {
    #[error("descriptor key cannot be empty")]
    EmptyKey,

    #[error("descriptor key contains leading or trailing whitespace: {0}")]
    KeyWhitespace(String),

    #[error("descriptor key contains a control character: {0}")]
    KeyControlCharacter(String),

    #[error("descriptor id mismatch for key '{key}': expected {expected}, got {actual}")]
    IdMismatch {
        key: DescriptorKey,
        expected: DescriptorId,
        actual: DescriptorId,
    },

    #[error("descriptor conflict for key '{key}'")]
    KeyConflict { key: DescriptorKey },

    #[error("descriptor conflict for id '{id}'")]
    IdConflict { id: DescriptorId },

    #[error("descriptor field '{field}' appears more than once in '{descriptor}'")]
    DuplicateField {
        descriptor: DescriptorKey,
        field: String,
    },

    #[error("descriptor manifest version {actual} is not supported; expected {expected}")]
    UnsupportedManifestVersion { expected: u32, actual: u32 },
}

// ---------------------------------------------------------------------------
// Stable identity
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DescriptorKey(String);

impl DescriptorKey {
    pub fn new(key: impl Into<String>) -> Result<Self, DescriptorError> {
        let key = key.into();
        if key.is_empty() {
            return Err(DescriptorError::EmptyKey);
        }
        if key.trim() != key {
            return Err(DescriptorError::KeyWhitespace(key));
        }
        if key.chars().any(char::is_control) {
            return Err(DescriptorError::KeyControlCharacter(key));
        }
        Ok(Self(key))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn descriptor_id(&self) -> DescriptorId {
        DescriptorId::from_key(self)
    }
}

impl fmt::Display for DescriptorKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for DescriptorKey {
    type Err = DescriptorError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::new(s)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DescriptorId(Uuid);

impl DescriptorId {
    pub fn from_key(key: &DescriptorKey) -> Self {
        let name = format!("{DESCRIPTOR_URI_PREFIX}{}", key.as_str());
        Self(Uuid::new_v5(&Uuid::NAMESPACE_URL, name.as_bytes()))
    }

    pub fn from_uuid(uuid: Uuid) -> Self {
        Self(uuid)
    }

    pub fn uuid(self) -> Uuid {
        self.0
    }
}

impl fmt::Debug for DescriptorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let simple = self.0.simple().to_string();
        write!(f, "DescriptorId({})", &simple[..8])
    }
}

impl fmt::Display for DescriptorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl FromStr for DescriptorId {
    type Err = uuid::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self(Uuid::parse_str(s)?))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FieldId(Uuid);

impl FieldId {
    pub fn from_component_field(component_key: &DescriptorKey, field_path: &str) -> Self {
        let name = format!(
            "{DESCRIPTOR_URI_PREFIX}{}#field/{field_path}",
            component_key.as_str()
        );
        Self(Uuid::new_v5(&Uuid::NAMESPACE_URL, name.as_bytes()))
    }

    pub fn from_uuid(uuid: Uuid) -> Self {
        Self(uuid)
    }

    pub fn uuid(self) -> Uuid {
        self.0
    }
}

impl fmt::Debug for FieldId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let simple = self.0.simple().to_string();
        write!(f, "FieldId({})", &simple[..8])
    }
}

impl fmt::Display for FieldId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl FromStr for FieldId {
    type Err = uuid::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self(Uuid::parse_str(s)?))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DescriptorRef {
    pub id: DescriptorId,
    pub key: DescriptorKey,
}

impl DescriptorRef {
    pub fn new(key: DescriptorKey) -> Self {
        Self {
            id: key.descriptor_id(),
            key,
        }
    }
}

// ---------------------------------------------------------------------------
// Component descriptors
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ComponentCategory {
    Core,
    Rendering,
    Physics,
    Audio,
    Animation,
    Input,
    Ui,
    Scripting,
    Editor,
    Tooling,
    Custom(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentClassification {
    pub authoring: bool,
    pub runtime_only: bool,
    pub hidden: bool,
    pub serializable: bool,
    pub script_visible: bool,
}

impl ComponentClassification {
    pub const fn authoring() -> Self {
        Self {
            authoring: true,
            runtime_only: false,
            hidden: false,
            serializable: true,
            script_visible: true,
        }
    }

    pub const fn runtime_only() -> Self {
        Self {
            authoring: false,
            runtime_only: true,
            hidden: true,
            serializable: false,
            script_visible: false,
        }
    }

    pub const fn hidden_serializable() -> Self {
        Self {
            authoring: false,
            runtime_only: false,
            hidden: true,
            serializable: true,
            script_visible: false,
        }
    }
}

impl Default for ComponentClassification {
    fn default() -> Self {
        Self::authoring()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentDescriptor {
    pub id: DescriptorId,
    pub key: DescriptorKey,
    pub name: String,
    pub display_name: String,
    pub category: ComponentCategory,
    pub classification: ComponentClassification,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required: Vec<DescriptorRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout_hash: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<FieldDescriptor>,
}

impl ComponentDescriptor {
    pub fn new(
        key: DescriptorKey,
        name: impl Into<String>,
        display_name: impl Into<String>,
        category: ComponentCategory,
        classification: ComponentClassification,
    ) -> Self {
        Self {
            id: key.descriptor_id(),
            key,
            name: name.into(),
            display_name: display_name.into(),
            category,
            classification,
            required: Vec::new(),
            layout_hash: None,
            fields: Vec::new(),
        }
    }

    pub fn validate(&self) -> Result<(), DescriptorError> {
        let expected = self.key.descriptor_id();
        if self.id != expected {
            return Err(DescriptorError::IdMismatch {
                key: self.key.clone(),
                expected,
                actual: self.id,
            });
        }

        let mut seen = std::collections::HashSet::new();
        for field in &self.fields {
            if !seen.insert(field.name.as_str()) {
                return Err(DescriptorError::DuplicateField {
                    descriptor: self.key.clone(),
                    field: field.name.clone(),
                });
            }
        }

        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Field descriptors
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldDescriptor {
    pub name: String,
    pub display_name: String,
    pub ty: FieldType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_value: Option<DescriptorValue>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attributes: Vec<FieldAttribute>,
    pub visibility: FieldVisibility,
}

impl FieldDescriptor {
    pub fn new(name: impl Into<String>, display_name: impl Into<String>, ty: FieldType) -> Self {
        Self {
            name: name.into(),
            display_name: display_name.into(),
            ty,
            default_value: None,
            attributes: Vec::new(),
            visibility: FieldVisibility::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum FieldType {
    Bool,
    I32,
    I64,
    U32,
    U64,
    F32,
    F64,
    String,
    Vec2,
    Vec3,
    Vec4,
    Quat,
    Color,
    Enum { variants: Vec<String> },
    AssetRef { asset_type: Option<DescriptorRef> },
    EntityRef,
    Table { fields: Vec<FieldDescriptor> },
    Array { element: Box<FieldType> },
    Bytes,
    Custom { descriptor: DescriptorRef },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldVisibility {
    pub serializable: bool,
    pub editor_visible: bool,
    pub script_visible: bool,
}

impl FieldVisibility {
    pub const fn hidden_runtime() -> Self {
        Self {
            serializable: false,
            editor_visible: false,
            script_visible: false,
        }
    }
}

impl Default for FieldVisibility {
    fn default() -> Self {
        Self {
            serializable: true,
            editor_visible: true,
            script_visible: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DescriptorValue(pub serde_json::Value);

impl DescriptorValue {
    pub fn new(value: impl Into<serde_json::Value>) -> Self {
        Self(value.into())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldAttribute {
    pub name: String,
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub arguments: serde_json::Value,
}

impl FieldAttribute {
    pub fn marker(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            arguments: serde_json::Value::Null,
        }
    }
}

// ---------------------------------------------------------------------------
// Registry and manifests
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegisterOutcome {
    Registered,
    AlreadyRegistered,
}

#[derive(Debug, Default)]
pub struct DescriptorRegistry {
    components: Vec<ComponentDescriptor>,
    by_id: HashMap<DescriptorId, usize>,
    by_key: HashMap<DescriptorKey, usize>,
    by_name: HashMap<String, DescriptorId>,
}

impl DescriptorRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_component(
        &mut self,
        descriptor: ComponentDescriptor,
    ) -> Result<RegisterOutcome, DescriptorError> {
        descriptor.validate()?;

        if let Some(&idx) = self.by_key.get(&descriptor.key) {
            if self.components[idx] == descriptor {
                return Ok(RegisterOutcome::AlreadyRegistered);
            }
            return Err(DescriptorError::KeyConflict {
                key: descriptor.key,
            });
        }

        if let Some(&idx) = self.by_id.get(&descriptor.id) {
            if self.components[idx] == descriptor {
                return Ok(RegisterOutcome::AlreadyRegistered);
            }
            return Err(DescriptorError::IdConflict { id: descriptor.id });
        }

        let idx = self.components.len();
        self.by_name.insert(descriptor.name.clone(), descriptor.id);
        self.by_id.insert(descriptor.id, idx);
        self.by_key.insert(descriptor.key.clone(), idx);
        self.components.push(descriptor);

        Ok(RegisterOutcome::Registered)
    }

    pub fn get_component(&self, id: DescriptorId) -> Option<&ComponentDescriptor> {
        self.by_id.get(&id).map(|&idx| &self.components[idx])
    }

    pub fn get_component_by_key(&self, key: &DescriptorKey) -> Option<&ComponentDescriptor> {
        self.by_key.get(key).map(|&idx| &self.components[idx])
    }

    pub fn get_component_by_name(&self, name: &str) -> Option<&ComponentDescriptor> {
        self.by_name
            .get(name)
            .and_then(|id| self.get_component(*id))
    }

    pub fn components(&self) -> &[ComponentDescriptor] {
        &self.components
    }

    pub fn extend_manifest(&mut self, manifest: DescriptorManifest) -> Result<(), DescriptorError> {
        manifest.validate()?;
        for descriptor in manifest.components {
            self.register_component(descriptor)?;
        }
        Ok(())
    }

    pub fn to_manifest(&self) -> DescriptorManifest {
        DescriptorManifest {
            schema_version: DescriptorManifest::SCHEMA_VERSION,
            components: self.components.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DescriptorManifest {
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<ComponentDescriptor>,
}

impl DescriptorManifest {
    pub const SCHEMA_VERSION: u32 = 1;

    pub fn new() -> Self {
        Self {
            schema_version: Self::SCHEMA_VERSION,
            components: Vec::new(),
        }
    }

    pub fn validate(&self) -> Result<(), DescriptorError> {
        if self.schema_version != Self::SCHEMA_VERSION {
            return Err(DescriptorError::UnsupportedManifestVersion {
                expected: Self::SCHEMA_VERSION,
                actual: self.schema_version,
            });
        }

        let mut registry = DescriptorRegistry::new();
        for descriptor in &self.components {
            registry.register_component(descriptor.clone())?;
        }
        Ok(())
    }
}

impl Default for DescriptorManifest {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn transform_descriptor() -> ComponentDescriptor {
        let mut descriptor = ComponentDescriptor::new(
            DescriptorKey::new("acacia.core.Transform3D").unwrap(),
            "Transform3D",
            "Transform3D",
            ComponentCategory::Core,
            ComponentClassification::authoring(),
        );
        descriptor.fields.push(FieldDescriptor::new(
            "position",
            "Position",
            FieldType::Vec3,
        ));
        descriptor.fields.push(FieldDescriptor::new(
            "rotation",
            "Rotation",
            FieldType::Quat,
        ));
        descriptor
            .fields
            .push(FieldDescriptor::new("scale", "Scale", FieldType::Vec3));
        descriptor
    }

    #[test]
    fn descriptor_id_is_deterministic_from_key() {
        let key = DescriptorKey::new("acacia.core.Transform3D").unwrap();
        assert_eq!(DescriptorId::from_key(&key), DescriptorId::from_key(&key));
    }

    #[test]
    fn registry_is_idempotent_for_identical_descriptor() {
        let descriptor = transform_descriptor();
        let mut registry = DescriptorRegistry::new();
        assert_eq!(
            registry.register_component(descriptor.clone()).unwrap(),
            RegisterOutcome::Registered
        );
        assert_eq!(
            registry.register_component(descriptor).unwrap(),
            RegisterOutcome::AlreadyRegistered
        );
    }

    #[test]
    fn registry_rejects_same_key_with_different_body() {
        let descriptor = transform_descriptor();
        let mut changed = descriptor.clone();
        changed.display_name = "Moved Transform".to_string();

        let mut registry = DescriptorRegistry::new();
        registry.register_component(descriptor).unwrap();
        assert!(matches!(
            registry.register_component(changed),
            Err(DescriptorError::KeyConflict { .. })
        ));
    }

    #[test]
    fn descriptor_rejects_wrong_id() {
        let mut descriptor = transform_descriptor();
        descriptor.id = DescriptorId::from_key(&DescriptorKey::new("acacia.core.Camera").unwrap());
        assert!(matches!(
            descriptor.validate(),
            Err(DescriptorError::IdMismatch { .. })
        ));
    }

    #[test]
    fn manifest_round_trips_through_json() {
        let mut registry = DescriptorRegistry::new();
        registry.register_component(transform_descriptor()).unwrap();

        let manifest = registry.to_manifest();
        let json = serde_json::to_string_pretty(&manifest).unwrap();
        let decoded: DescriptorManifest = serde_json::from_str(&json).unwrap();
        decoded.validate().unwrap();
        assert_eq!(decoded, manifest);
    }
}

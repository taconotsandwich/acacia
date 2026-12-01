//! The descriptor *manifest* layer: the JSON wire format editor and codegen
//! tooling exchange component descriptors through.
//!
//! `acacia-api-desc` is the descriptor data model itself and is linked by the
//! shipped runtime (node-file decode resolves stable descriptor and field
//! ids). This crate is the tooling-only layer above it -- manifest assembly,
//! versioning, and whole-set validation -- and must never be reachable from a
//! shipped-runtime dependency path.

#![forbid(unsafe_code)]

use std::collections::HashMap;

use acacia_api_desc::{ComponentDescriptor, DescriptorError, DescriptorId, DescriptorKey};
pub mod native;

pub use native::{
    NATIVE_BEHAVIOR_MANIFEST_FILE, NATIVE_DATA_MANIFEST_FILE, NATIVE_MANIFEST_SCHEMA_V1, NativeBehaviorEntry,
    NativeBehaviorManifest, NativeDataEntry, NativeDataManifest,
};

use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("descriptor manifest: unsupported version {actual}; expected {expected}")]
    UnsupportedVersion { expected: u32, actual: u32 },

    #[error("descriptor conflict for key '{key}'")]
    KeyConflict { key: DescriptorKey },

    #[error("descriptor conflict for id '{id}'")]
    IdConflict { id: DescriptorId },

    #[error(transparent)]
    Descriptor(#[from] DescriptorError),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DescriptorManifest {
    pub schema_version: u32,
    pub components: Vec<ComponentDescriptor>,
}

impl DescriptorManifest {
    pub const SCHEMA_V1: u32 = 1;

    pub fn new() -> Self {
        Self {
            schema_version: Self::SCHEMA_V1,
            components: Vec::new(),
        }
    }

    /// Validate the manifest as a whole: the schema version must be the one
    /// this build understands, every descriptor must be internally valid, and
    /// no two differing descriptors may share a key or an id (byte-identical
    /// repeats are tolerated, mirroring idempotent registration).
    pub fn validate(&self) -> Result<(), ManifestError> {
        if self.schema_version != Self::SCHEMA_V1 {
            return Err(ManifestError::UnsupportedVersion {
                expected: Self::SCHEMA_V1,
                actual: self.schema_version,
            });
        }

        let mut by_key: HashMap<&DescriptorKey, &ComponentDescriptor> = HashMap::new();
        let mut by_id: HashMap<DescriptorId, &ComponentDescriptor> = HashMap::new();
        for descriptor in &self.components {
            descriptor.validate()?;

            if let Some(&existing) = by_key.get(&descriptor.key) {
                if existing == descriptor {
                    continue;
                }
                return Err(ManifestError::KeyConflict {
                    key: descriptor.key.clone(),
                });
            }
            if let Some(&existing) = by_id.get(&descriptor.id) {
                if existing == descriptor {
                    continue;
                }
                return Err(ManifestError::IdConflict { id: descriptor.id });
            }

            by_key.insert(&descriptor.key, descriptor);
            by_id.insert(descriptor.id, descriptor);
        }

        Ok(())
    }
}

impl Default for DescriptorManifest {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::{ComponentDescriptor, DescriptorError, DescriptorId, DescriptorKey};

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
            schema_version: DescriptorManifest::SCHEMA_V1,
            components: self.components.clone(),
        }
    }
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

    pub fn validate(&self) -> Result<(), DescriptorError> {
        if self.schema_version != Self::SCHEMA_V1 {
            return Err(DescriptorError::UnsupportedManifestVersion {
                expected: Self::SCHEMA_V1,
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

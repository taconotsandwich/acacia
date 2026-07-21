use std::collections::BTreeMap;

use acacia_rhi::{
    BackendId, PipelineConstantType, ShaderDescriptor, ShaderEntryPointId, ShaderStage,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderEntryPoint {
    pub stage: ShaderStage,
    pub name: String,
    pub id: ShaderEntryPointId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderOverride {
    pub name: String,
    pub id: u32,
    pub ty: PipelineConstantType,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderArtifactPackage {
    artifacts: Vec<ShaderDescriptor>,
    entries: Vec<ShaderEntryPoint>,
    overrides: Vec<ShaderOverride>,
}

impl ShaderArtifactPackage {
    pub fn new(
        artifacts: Vec<ShaderDescriptor>,
        entries: Vec<ShaderEntryPoint>,
        overrides: Vec<ShaderOverride>,
    ) -> Result<Self, String> {
        if artifacts.is_empty() {
            return Err("shader package has no backend artifacts".to_string());
        }
        if entries.is_empty() {
            return Err("shader package has no entry points".to_string());
        }
        let interface_digest = artifacts[0].interface_digest;
        let package_digest = artifacts[0].package_digest;
        if artifacts.iter().any(|artifact| {
            artifact.interface_digest != interface_digest
                || artifact.package_digest != package_digest
        }) {
            return Err(
                "shader package artifacts do not share one package and interface identity"
                    .to_string(),
            );
        }
        let mut backend_ids = Vec::new();
        for artifact in &artifacts {
            if backend_ids.contains(&artifact.artifact.backend) {
                return Err("shader package contains duplicate backend artifacts".to_string());
            }
            backend_ids.push(artifact.artifact.backend);
        }
        let mut entry_keys = BTreeMap::new();
        for entry in &entries {
            if entry.name.is_empty()
                || entry_keys
                    .insert((entry.stage, entry.name.clone()), entry.id)
                    .is_some()
            {
                return Err("shader package contains an invalid or duplicate entry point".into());
            }
        }
        let mut override_names = Vec::new();
        let mut override_ids = Vec::new();
        for value in &overrides {
            if value.name.is_empty()
                || override_names.contains(&value.name)
                || override_ids.contains(&value.id)
            {
                return Err("shader package contains an invalid or duplicate override".into());
            }
            override_names.push(value.name.clone());
            override_ids.push(value.id);
        }
        Ok(Self {
            artifacts,
            entries,
            overrides,
        })
    }

    #[must_use]
    pub fn artifact(&self, backend: BackendId) -> Option<&ShaderDescriptor> {
        self.artifacts
            .iter()
            .find(|artifact| artifact.artifact.backend == backend)
    }

    #[must_use]
    pub fn artifacts(&self) -> &[ShaderDescriptor] {
        &self.artifacts
    }

    #[must_use]
    pub fn entries(&self) -> &[ShaderEntryPoint] {
        &self.entries
    }

    #[must_use]
    pub fn overrides(&self) -> &[ShaderOverride] {
        &self.overrides
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ShaderModuleDescriptor<'a> {
    pub label: Option<&'a str>,
    pub package: &'a ShaderArtifactPackage,
}

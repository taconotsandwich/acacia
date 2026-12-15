use std::collections::BTreeMap;

use acacia_rhi::{BackendId, PipelineConstantType, ShaderDescriptor, ShaderEntryPointId, ShaderStage};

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

/// Error returned when constructing a [`ShaderArtifactPackage`] from invalid or
/// inconsistent backend descriptors, entry points, or overrides.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShaderArtifactPackageError {
    #[error("shader package has no backend artifacts")]
    EmptyArtifacts,
    #[error("shader package has no entry points")]
    EmptyEntryPoints,
    #[error("shader package artifacts do not share one package and interface identity")]
    MismatchedDigest,
    #[error("shader package contains duplicate backend artifacts for {0:?}")]
    DuplicateBackend(BackendId),
    #[error("shader package contains an empty entry point name")]
    EmptyEntryPointName,
    #[error("shader package contains duplicate entry point '{name}' for stage {stage:?}")]
    DuplicateEntryPoint { stage: ShaderStage, name: String },
    #[error("shader package contains an empty override name")]
    EmptyOverrideName,
    #[error("shader package contains duplicate override name '{0}'")]
    DuplicateOverrideName(String),
    #[error("shader package contains duplicate override id {0}")]
    DuplicateOverrideId(u32),
}

impl ShaderArtifactPackage {
    pub fn new(
        artifacts: Vec<ShaderDescriptor>,
        entries: Vec<ShaderEntryPoint>,
        overrides: Vec<ShaderOverride>,
    ) -> Result<Self, ShaderArtifactPackageError> {
        if artifacts.is_empty() {
            return Err(ShaderArtifactPackageError::EmptyArtifacts);
        }
        if entries.is_empty() {
            return Err(ShaderArtifactPackageError::EmptyEntryPoints);
        }
        let interface_digest = artifacts[0].interface_digest;
        let package_digest = artifacts[0].package_digest;
        if artifacts
            .iter()
            .any(|artifact| artifact.interface_digest != interface_digest || artifact.package_digest != package_digest)
        {
            return Err(ShaderArtifactPackageError::MismatchedDigest);
        }
        let mut backend_ids = Vec::new();
        for artifact in &artifacts {
            if backend_ids.contains(&artifact.artifact.backend) {
                return Err(ShaderArtifactPackageError::DuplicateBackend(artifact.artifact.backend));
            }
            backend_ids.push(artifact.artifact.backend);
        }
        let mut entry_keys = BTreeMap::new();
        for entry in &entries {
            if entry.name.is_empty() {
                return Err(ShaderArtifactPackageError::EmptyEntryPointName);
            }
            if entry_keys.insert((entry.stage, entry.name.clone()), entry.id).is_some() {
                return Err(ShaderArtifactPackageError::DuplicateEntryPoint {
                    stage: entry.stage,
                    name: entry.name.clone(),
                });
            }
        }
        let mut override_names = Vec::new();
        let mut override_ids = Vec::new();
        for value in &overrides {
            if value.name.is_empty() {
                return Err(ShaderArtifactPackageError::EmptyOverrideName);
            }
            if override_names.contains(&value.name) {
                return Err(ShaderArtifactPackageError::DuplicateOverrideName(value.name.clone()));
            }
            if override_ids.contains(&value.id) {
                return Err(ShaderArtifactPackageError::DuplicateOverrideId(value.id));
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

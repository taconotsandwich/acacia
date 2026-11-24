mod ash;
mod metadata;
mod metal;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;
use std::time::Instant;

use acacia_gpu::ShaderArtifactPackage;
use acacia_rhi::{
    ArtifactFormatId, BackendId, ShaderAbiCore, ShaderAbiEntry, ShaderArtifact, ShaderDescriptor,
};
use acacia_rhi_wgpu::{WgpuBackendAbi, WgpuOverrideMap, encode_wgpu_backend_abi};
use acacia_shader::{ComposedVariant, Shader, ShaderLibrary};
use sha2::{Digest, Sha256};

use crate::{CrateRegistry, ENGINE_SHADER_REGISTRIES, ProjectShaderSource, compose_project_shader};

pub(crate) use metadata::PreparedVariant;
#[cfg(feature = "acacia-rendering3d")]
pub(crate) use metadata::prepare_variant;
use metadata::{digest_nonzero, prepare_composed_variants, prepare_variants, shader_asset};
use metal::compile_metal_variants;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShaderBackend {
    Wgpu,
    Metal,
    Ash,
}

impl ShaderBackend {
    pub const ALL: &'static [Self] = &[Self::Wgpu, Self::Metal, Self::Ash];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Wgpu => "wgpu",
            Self::Metal => "metal",
            Self::Ash => "ash",
        }
    }

    /// The backend `acacia-gpu` links for `target_os` when its `wgpu` feature
    /// is off, matching the player's rule in acacia-build. A build script
    /// passes `CARGO_CFG_TARGET_OS`, since it runs on the host.
    pub fn native_for_target_os(target_os: &str) -> Self {
        match target_os {
            "macos" => Self::Metal,
            "linux" | "windows" => Self::Ash,
            _ => Self::Wgpu,
        }
    }

    /// The backends a tool built for `target_os` links: wgpu next to the
    /// native backend, matching the tool rule in acacia-build, so its user can
    /// pick either at launch.
    pub fn tool_backends_for_target_os(target_os: &str) -> Vec<Self> {
        match Self::native_for_target_os(target_os) {
            Self::Wgpu => vec![Self::Wgpu],
            native => vec![native, Self::Wgpu],
        }
    }
}

impl fmt::Display for ShaderBackend {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShaderLibraryBuildError {
    Process(acacia_process_supervisor::ProcessRunError),
    Other(String),
}

impl ShaderLibraryBuildError {
    fn new(reason: impl Into<String>) -> Self {
        Self::Other(reason.into())
    }
}

impl fmt::Display for ShaderLibraryBuildError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Process(error) => write!(formatter, "shader library build failed: {error}"),
            Self::Other(reason) => write!(formatter, "shader library build failed: {reason}"),
        }
    }
}

impl std::error::Error for ShaderLibraryBuildError {}

impl From<String> for ShaderLibraryBuildError {
    fn from(reason: String) -> Self {
        Self::Other(reason)
    }
}

impl From<acacia_process_supervisor::ProcessRunError> for ShaderLibraryBuildError {
    fn from(error: acacia_process_supervisor::ProcessRunError) -> Self {
        Self::Process(error)
    }
}

#[derive(Debug, Clone)]
pub struct BuiltProjectShader {
    pub library_key: String,
    pub asset: Option<Shader>,
}

pub fn build_engine_shader_library(
    backends: &[ShaderBackend],
) -> Result<ShaderLibrary, ShaderLibraryBuildError> {
    build_shader_library(ENGINE_SHADER_REGISTRIES, backends)
}

pub fn build_shader_library(
    registries: &[CrateRegistry],
    backends: &[ShaderBackend],
) -> Result<ShaderLibrary, ShaderLibraryBuildError> {
    let variants = prepare_variants(registries).map_err(ShaderLibraryBuildError::new)?;
    build_prepared_shader_library(variants, backends, None, &|| false)
}

pub fn build_player_shader_library(
    engine_registries: &[CrateRegistry],
    project: &[ProjectShaderSource],
    content_variants: &[ComposedVariant],
    backends: &[ShaderBackend],
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(ShaderLibrary, Vec<BuiltProjectShader>), ShaderLibraryBuildError> {
    acacia_process_supervisor::check_cancellation("build player shaders", deadline, should_cancel)?;
    let mut library_keys = BTreeSet::new();
    let mut imports = BTreeMap::new();
    for shader in project {
        if shader.library_key.is_empty() || !library_keys.insert(shader.library_key.clone()) {
            return Err(ShaderLibraryBuildError::new(format!(
                "project shader library key '{}' is empty or duplicated",
                shader.library_key
            )));
        }
        if shader.virtual_path.is_empty()
            || imports
                .insert(shader.virtual_path.clone(), shader.source.clone())
                .is_some()
        {
            return Err(ShaderLibraryBuildError::new(format!(
                "project shader path '{}' is empty or duplicated",
                shader.virtual_path
            )));
        }
    }

    let composed = project
        .iter()
        .map(|shader| compose_project_shader(shader, &imports))
        .collect::<Result<Vec<_>, _>>()
        .map_err(ShaderLibraryBuildError::new)?;
    let project_variants =
        prepare_composed_variants(composed).map_err(ShaderLibraryBuildError::new)?;
    let mut built_project = Vec::with_capacity(project_variants.len());
    let mut runtime_project = Vec::new();
    for variant in project_variants {
        let library_key = variant.key.shader.clone();
        let asset = if variant.entries.is_empty() {
            None
        } else {
            let asset = shader_asset(&variant).map_err(ShaderLibraryBuildError::new)?;
            runtime_project.push(variant);
            Some(asset)
        };
        built_project.push(BuiltProjectShader { library_key, asset });
    }

    let mut variants = prepare_variants(engine_registries).map_err(ShaderLibraryBuildError::new)?;
    let mut unique_content = Vec::<ComposedVariant>::new();
    for variant in content_variants {
        if let Some(existing) = unique_content.iter().find(|existing| {
            existing.set_name == variant.set_name && existing.defines == variant.defines
        }) {
            if existing.wgsl != variant.wgsl {
                return Err(ShaderLibraryBuildError::new(format!(
                    "content shader variant '{}' with defines {:?} was composed inconsistently",
                    variant.set_name, variant.defines
                )));
            }
        } else {
            unique_content.push(variant.clone());
        }
    }
    let content_variants =
        prepare_composed_variants(unique_content).map_err(ShaderLibraryBuildError::new)?;
    for content in content_variants {
        if let Some(existing) = variants.iter().find(|variant| variant.key == content.key) {
            if existing.wgsl != content.wgsl {
                return Err(ShaderLibraryBuildError::new(format!(
                    "engine/content shader variant '{}' with defines {:?} disagrees",
                    content.key.shader, content.key.defines
                )));
            }
        } else {
            variants.push(content);
        }
    }
    variants.extend(runtime_project);
    variants.sort_by(|left, right| left.key.cmp(&right.key));
    for pair in variants.windows(2) {
        if pair[0].key == pair[1].key {
            return Err(ShaderLibraryBuildError::new(format!(
                "duplicate engine/project shader variant '{}' with defines {:?}",
                pair[0].key.shader, pair[0].key.defines
            )));
        }
    }
    let library = build_prepared_shader_library(variants, backends, deadline, should_cancel)?;
    built_project.sort_by(|left, right| left.library_key.cmp(&right.library_key));
    Ok((library, built_project))
}

fn build_prepared_shader_library(
    variants: Vec<PreparedVariant>,
    backends: &[ShaderBackend],
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<ShaderLibrary, ShaderLibraryBuildError> {
    acacia_process_supervisor::check_cancellation("build shader library", deadline, should_cancel)?;
    let requested: BTreeSet<_> = backends.iter().copied().collect();
    if requested.is_empty() {
        return Err(ShaderLibraryBuildError::new(
            "at least one shader backend must be selected",
        ));
    }
    if requested.len() != backends.len() {
        return Err(ShaderLibraryBuildError::new(
            "shader backend selection contains duplicates",
        ));
    }

    let metal = if requested.contains(&ShaderBackend::Metal) {
        Some(compile_metal_variants(&variants, deadline, should_cancel)?)
    } else {
        None
    };

    let mut packages = Vec::with_capacity(variants.len());
    for (index, variant) in variants.iter().enumerate() {
        acacia_process_supervisor::check_cancellation(
            "emit shader package",
            deadline,
            should_cancel,
        )?;
        let mut artifacts = Vec::with_capacity(requested.len());
        if requested.contains(&ShaderBackend::Wgpu) {
            artifacts.push(wgpu_artifact(variant)?);
        }
        if requested.contains(&ShaderBackend::Ash) {
            let ash = ash::compile_ash_variant(variant).map_err(ShaderLibraryBuildError::new)?;
            artifacts.push(artifact(
                BackendId::VULKAN,
                ArtifactFormatId::SPIR_V,
                ash.payload,
                ash.backend_abi,
            ));
        }
        if let Some(metal) = &metal {
            artifacts.push(artifact(
                BackendId::METAL,
                ArtifactFormatId::METAL_LIBRARY,
                Arc::clone(&metal[index].payload),
                Arc::clone(&metal[index].backend_abi),
            ));
        }
        artifacts.sort_by_key(|artifact| artifact.backend.get());
        let package_digest = package_digest(variant, &artifacts);
        let descriptors = artifacts
            .into_iter()
            .map(|artifact| ShaderDescriptor {
                label: Some(variant.key.shader.clone()),
                package_digest,
                artifact_digest: artifact.digest,
                interface_digest: variant.interface_digest,
                artifact: ShaderArtifact {
                    backend: artifact.backend,
                    format: artifact.format,
                    payload: artifact.payload,
                    backend_abi: artifact.backend_abi,
                },
            })
            .collect();
        let package = ShaderArtifactPackage::new(
            descriptors,
            variant.entries.clone(),
            variant.overrides.clone(),
        )
        .map_err(ShaderLibraryBuildError::new)?;
        packages.push((variant.key.clone(), package));
    }
    ShaderLibrary::from_packages(packages)
        .map_err(|error| ShaderLibraryBuildError::new(error.to_string()))
}

fn wgpu_artifact(variant: &PreparedVariant) -> Result<BuiltArtifact, ShaderLibraryBuildError> {
    let entry_points = variant
        .entries
        .iter()
        .map(|entry| ShaderAbiEntry {
            id: entry.id,
            stage: entry.stage,
            emitted_symbol: entry.name.clone(),
            extension: (),
        })
        .collect();
    let overrides = variant
        .overrides
        .iter()
        .map(|value| WgpuOverrideMap {
            logical_id: value.id,
            emitted_name: value.name.clone(),
        })
        .collect();
    let abi = WgpuBackendAbi {
        shader: ShaderAbiCore {
            interface_digest: variant.interface_digest,
            entry_points,
        },
        overrides,
        immediate_data_size: variant.immediate_data_size,
        immediate_stages: variant.immediate_stages,
    };
    let backend_abi = encode_wgpu_backend_abi(&abi)
        .map_err(|error| ShaderLibraryBuildError::new(error.to_string()))?;
    Ok(artifact(
        BackendId::WGPU,
        ArtifactFormatId::WGPU_WGSL,
        variant.wgsl.as_bytes().into(),
        backend_abi.into(),
    ))
}

struct BuiltArtifact {
    backend: BackendId,
    format: ArtifactFormatId,
    payload: Arc<[u8]>,
    backend_abi: Arc<[u8]>,
    digest: [u8; 32],
}

fn artifact(
    backend: BackendId,
    format: ArtifactFormatId,
    payload: Arc<[u8]>,
    backend_abi: Arc<[u8]>,
) -> BuiltArtifact {
    let backend_bytes = backend.get().to_le_bytes();
    let format_bytes = format.get().to_le_bytes();
    let digest = digest_nonzero([
        b"acacia-shader-artifact-v1".as_slice(),
        backend_bytes.as_slice(),
        format_bytes.as_slice(),
        payload.as_ref(),
        backend_abi.as_ref(),
    ]);
    BuiltArtifact {
        backend,
        format,
        payload,
        backend_abi,
        digest,
    }
}

fn package_digest(variant: &PreparedVariant, artifacts: &[BuiltArtifact]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hash_field(&mut hasher, b"acacia-shader-package-v1");
    hash_field(&mut hasher, variant.key.shader.as_bytes());
    for define in &variant.key.defines {
        hash_field(&mut hasher, define.as_bytes());
    }
    hash_field(&mut hasher, &variant.interface_digest);
    for artifact in artifacts {
        hash_field(&mut hasher, &artifact.digest);
    }
    let mut digest: [u8; 32] = hasher.finalize().into();
    if digest == [0; 32] {
        digest[0] = 1;
    }
    digest
}

fn hash_field(hasher: &mut Sha256, value: &[u8]) {
    hasher.update((value.len() as u64).to_le_bytes());
    hasher.update(value);
}

#[cfg(test)]
#[path = "tests/package/mod.rs"]
mod tests;

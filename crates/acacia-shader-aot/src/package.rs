mod ash;
mod metadata;
#[cfg(any(test, feature = "test-support"))]
pub mod metal;
#[cfg(not(any(test, feature = "test-support")))]
pub(crate) mod metal;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use acacia_core::ShaderBackend;
use acacia_gpu::ShaderArtifactPackage;
use acacia_rhi::{ArtifactFormatId, BackendId, ShaderAbiCore, ShaderAbiEntry, ShaderArtifact, ShaderDescriptor};
use acacia_rhi_wgpu::{WgpuBackendAbi, WgpuOverrideMap, encode_wgpu_backend_abi};
use acacia_shader::{ComposedVariant, Shader, ShaderLibrary};
use sha2::{Digest, Sha256};

use acacia_shader_groups::CrateRegistry;

use crate::project::{ProjectShaderSource, compose_project_shader_variant, validate_surface_material_layout};

pub use metadata::{EntryMetadata, PreparedVariant, VariantPrepareError, prepare_variant};
use metadata::{digest_nonzero, prepare_composed_variants, prepare_variants, shader_asset};
#[cfg(any(test, feature = "test-support"))]
pub use metal::MetalEmitError;
use metal::compile_metal_variants;
pub use metal::metal_toolchain_fingerprint;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShaderLibraryBuildError {
    #[error("shader library build failed: {0}")]
    Process(acacia_process_supervisor::ProcessRunError),
    #[error("shader library build failed: {0}")]
    Build(String),
}

impl ShaderLibraryBuildError {
    fn new(reason: impl Into<String>) -> Self {
        Self::Build(reason.into())
    }
}

impl From<String> for ShaderLibraryBuildError {
    fn from(reason: String) -> Self {
        Self::Build(reason)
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
    /// The plain variant's asset, or `None` for include-only WGSL.
    pub asset: Option<Shader>,
}

/// Compile one already-prepared shader variant into a [`ShaderArtifactPackage`]
/// for the requested `backends`.
pub fn compile_prepared_variant(
    variant: &PreparedVariant,
    backends: &[ShaderBackend],
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<ShaderArtifactPackage, ShaderLibraryBuildError> {
    acacia_process_supervisor::check_cancellation("compile shader variant", deadline, should_cancel)?;
    let requested = validate_backends(backends)?;
    if variant.entries.is_empty() {
        return Err(ShaderLibraryBuildError::new(format!(
            "shader variant '{}' has no entry points",
            variant.key.shader
        )));
    }
    let metal = if requested.contains(&ShaderBackend::Metal) {
        let mut compiled = compile_metal_variants(std::slice::from_ref(variant), deadline, should_cancel)?;
        compiled.pop()
    } else {
        None
    };
    build_variant_package(variant, &requested, metal.as_ref())
}

/// Build the runtime [`Shader`] asset for a prepared variant, or `None` when
/// the shader has no entry points (include-only WGSL).
pub fn shader_asset_for_variant(variant: &PreparedVariant) -> Result<Option<Shader>, VariantPrepareError> {
    if variant.entries.is_empty() {
        Ok(None)
    } else {
        shader_asset(variant).map(Some)
    }
}

/// Stable fingerprint of the shader AOT compiler implementation, ABI versions,
/// and public `@acacia/` shader modules, cached once per process.
pub fn compiler_fingerprint() -> [u8; 32] {
    static FINGERPRINT: OnceLock<[u8; 32]> = OnceLock::new();
    *FINGERPRINT.get_or_init(|| {
        compute_compiler_fingerprint(
            env!("CARGO_PKG_VERSION"),
            acacia_shader::SHADER_ASSET_VERSION,
            acacia_rhi_wgpu::WGPU_SHADER_ABI_VERSION,
            crate::project_shader_abi_digest(),
            COMPILER_FINGERPRINT_SOURCES,
        )
    })
}

const COMPILER_FINGERPRINT_SOURCES: &[(&str, &[u8])] = &[
    ("Cargo.toml", include_bytes!("../Cargo.toml")),
    ("src/emit/backends.rs", include_bytes!("emit/backends.rs")),
    ("src/emit/vulkan_spirv.rs", include_bytes!("emit/vulkan_spirv.rs")),
    (
        "src/emit/spirv/sample_mask.rs",
        include_bytes!("emit/spirv/sample_mask.rs"),
    ),
    ("src/emit/spirv/workgroup.rs", include_bytes!("emit/spirv/workgroup.rs")),
    ("src/package.rs", include_bytes!("package.rs")),
    ("src/package/metadata.rs", include_bytes!("package/metadata.rs")),
    ("src/package/ash.rs", include_bytes!("package/ash.rs")),
    ("src/package/metal.rs", include_bytes!("package/metal.rs")),
    ("src/project.rs", include_bytes!("project.rs")),
    ("src/project/lit_sprite.rs", include_bytes!("project/lit_sprite.rs")),
    ("src/project/surface.rs", include_bytes!("project/surface.rs")),
    (
        "acacia-shader/src/compute_inputs.rs",
        include_bytes!("../../acacia-shader/src/compute_inputs.rs"),
    ),
];

fn compute_compiler_fingerprint(
    pkg_version: &str,
    shader_asset_version: u32,
    wgpu_abi_version: u32,
    project_abi_digest: [u8; 32],
    compiler_sources: &[(&str, &[u8])],
) -> [u8; 32] {
    let mut hasher = Sha256::new();
    crate::sha256_hash_field(&mut hasher, b"acacia-shader-compiler-fingerprint-v1");
    crate::sha256_hash_field(&mut hasher, pkg_version.as_bytes());
    crate::sha256_hash_field(&mut hasher, &shader_asset_version.to_le_bytes());
    crate::sha256_hash_field(&mut hasher, &wgpu_abi_version.to_le_bytes());
    crate::sha256_hash_field(&mut hasher, &project_abi_digest);
    for (name, bytes) in compiler_sources {
        crate::sha256_hash_field(&mut hasher, name.as_bytes());
        crate::sha256_hash_field(&mut hasher, bytes);
    }
    hasher.finalize().into()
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

    let mut built_project = Vec::with_capacity(project.len());
    let mut runtime_project = Vec::new();
    for shader in project {
        acacia_process_supervisor::check_cancellation("compose project shader", deadline, should_cancel)?;
        let composed = shader
            .define_sets()
            .iter()
            .map(|defines| {
                let defines = defines.iter().map(|define| (*define).to_owned()).collect();
                compose_project_shader_variant(shader, &imports, &defines)
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| ShaderLibraryBuildError::new(error.to_string()))?;
        let variants = prepare_composed_variants(composed).map_err(ShaderLibraryBuildError::new)?;
        validate_surface_material_layout(shader, &variants)
            .map_err(|error| ShaderLibraryBuildError::new(error.to_string()))?;
        let mut asset = None;
        for variant in variants {
            if variant.key.defines.is_empty() {
                asset = shader_asset_for_variant(&variant)
                    .map_err(|error| ShaderLibraryBuildError::new(error.to_string()))?;
            }
            if !variant.entries.is_empty() {
                runtime_project.push(variant);
            }
        }
        built_project.push(BuiltProjectShader {
            library_key: shader.library_key.clone(),
            asset,
        });
    }

    let mut variants = prepare_variants(engine_registries).map_err(ShaderLibraryBuildError::new)?;
    let mut unique_content = Vec::<ComposedVariant>::new();
    for variant in content_variants {
        if let Some(existing) = unique_content
            .iter()
            .find(|existing| existing.set_name == variant.set_name && existing.defines == variant.defines)
        {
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
    let content_variants = prepare_composed_variants(unique_content).map_err(ShaderLibraryBuildError::new)?;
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

fn validate_backends(backends: &[ShaderBackend]) -> Result<BTreeSet<ShaderBackend>, ShaderLibraryBuildError> {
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
    Ok(requested)
}

fn build_prepared_shader_library(
    variants: Vec<PreparedVariant>,
    backends: &[ShaderBackend],
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<ShaderLibrary, ShaderLibraryBuildError> {
    acacia_process_supervisor::check_cancellation("build shader library", deadline, should_cancel)?;
    let requested = validate_backends(backends)?;

    let metal = if requested.contains(&ShaderBackend::Metal) {
        Some(compile_metal_variants(&variants, deadline, should_cancel)?)
    } else {
        None
    };

    let mut packages = Vec::with_capacity(variants.len());
    for (index, variant) in variants.iter().enumerate() {
        acacia_process_supervisor::check_cancellation("emit shader package", deadline, should_cancel)?;
        let package = build_variant_package(variant, &requested, metal.as_ref().map(|items| &items[index]))?;
        packages.push((variant.key.clone(), package));
    }
    ShaderLibrary::from_packages(packages).map_err(|error| ShaderLibraryBuildError::new(error.to_string()))
}

fn build_variant_package(
    variant: &PreparedVariant,
    requested: &BTreeSet<ShaderBackend>,
    metal: Option<&metal::MetalVariantArtifact>,
) -> Result<ShaderArtifactPackage, ShaderLibraryBuildError> {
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
    if let Some(metal) = metal {
        artifacts.push(artifact(
            BackendId::METAL,
            ArtifactFormatId::METAL_LIBRARY,
            Arc::clone(&metal.payload),
            Arc::clone(&metal.backend_abi),
        ));
    }
    artifacts.sort_by_key(|artifact| artifact.backend.value());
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
    ShaderArtifactPackage::new(descriptors, variant.entries.clone(), variant.overrides.clone())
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
    let backend_abi = encode_wgpu_backend_abi(&abi).map_err(|error| ShaderLibraryBuildError::new(error.to_string()))?;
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

fn artifact(backend: BackendId, format: ArtifactFormatId, payload: Arc<[u8]>, backend_abi: Arc<[u8]>) -> BuiltArtifact {
    let backend_bytes = backend.value().to_le_bytes();
    let format_bytes = format.value().to_le_bytes();
    let digest = digest_nonzero([
        b"acacia-shader-artifact".as_slice(),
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
    crate::sha256_hash_field(&mut hasher, b"acacia-shader-package");
    crate::sha256_hash_field(&mut hasher, variant.key.shader.as_bytes());
    for define in &variant.key.defines {
        crate::sha256_hash_field(&mut hasher, define.as_bytes());
    }
    crate::sha256_hash_field(&mut hasher, &variant.interface_digest);
    for artifact in artifacts {
        crate::sha256_hash_field(&mut hasher, &artifact.digest);
    }
    let mut digest: [u8; 32] = hasher.finalize().into();
    if digest == [0; 32] {
        digest[0] = 1;
    }
    digest
}

#[cfg(test)]
#[path = "tests/package/mod.rs"]
mod tests;

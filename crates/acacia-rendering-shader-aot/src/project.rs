//! Shared project shader, material shader, and material instance compiler
//! backed by a content-addressed per-unit disk cache.

mod cache;
mod materials;
mod shaders;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::time::Instant;

use acacia_core::{AssetId, ShaderBackend};
use acacia_gpu::ShaderArtifactPackage;
use acacia_shader::{ShaderLibrary, VariantKey};
use acacia_shader_aot::{
    ShaderLibraryBuildError, compiler_fingerprint, metal_toolchain_fingerprint, project_shader_abi_digest,
    sha256_hash_field,
};
use sha2::{Digest, Sha256};

use crate::declared_inputs::DeclaredInputs;
use crate::surfaces::{SurfaceProviders, SurfaceShaderContracts};
use cache::material_compiler_fingerprint;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectShaderInput {
    pub asset_id: AssetId,
    pub virtual_path: String,
    pub source_sha256: [u8; 32],
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectMaterialInput {
    pub asset_id: AssetId,
    pub virtual_path: String,
    pub raw_sha256: [u8; 32],
    pub raw_bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviousCompiledShader {
    pub asset_id: AssetId,
    pub input_sha256: [u8; 32],
    pub interface_digest: [u8; 32],
    pub shader_bytes: Vec<u8>,
    /// Every variant of the shader in the previous library.
    pub packages: BTreeMap<VariantKey, ShaderArtifactPackage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviousCompiledMaterial {
    pub asset_id: AssetId,
    pub input_sha256: [u8; 32],
    pub compiled_bytes: Vec<u8>,
    pub dependencies: Vec<AssetId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviousFailedInput {
    pub input_sha256: [u8; 32],
    pub source_path: String,
    pub message: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PreviousProjectMaterialState {
    pub shaders: HashMap<AssetId, PreviousCompiledShader>,
    pub material_shaders: HashMap<AssetId, PreviousCompiledMaterial>,
    pub material_instances: HashMap<AssetId, PreviousCompiledMaterial>,
    pub failed_inputs: HashMap<AssetId, PreviousFailedInput>,
}

pub struct ProjectMaterialCompileRequest<'a> {
    pub cache_dir: &'a Path,
    pub backends: &'a [ShaderBackend],
    pub allow_compute: bool,
    pub include_editor_only: bool,
    pub isolate_failures: bool,
    /// `None` when the project leaves out the engine package that owns the
    /// surface passes; a surface material is then a failure.
    pub surface_contracts: Option<SurfaceShaderContracts>,
    pub shaders: &'a [ProjectShaderInput],
    pub material_shaders: &'a [ProjectMaterialInput],
    pub material_instances: &'a [ProjectMaterialInput],
    pub previous: &'a PreviousProjectMaterialState,
    pub deadline: Option<Instant>,
    pub should_cancel: &'a (dyn Fn() -> bool + Send + Sync),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompiledAssetOutput {
    Ready {
        bytes: Vec<u8>,
        dependencies: Vec<AssetId>,
        input_sha256: [u8; 32],
    },
    BuildOnly {
        input_sha256: [u8; 32],
    },
    Failed {
        source_path: String,
        message: String,
        input_sha256: [u8; 32],
        keep_last_good: bool,
    },
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ProjectMaterialCompileStats {
    pub shader_backend_cache_hits: usize,
    pub shader_backend_compiles: usize,
    pub material_shader_cache_hits: usize,
    pub material_shader_compiles: usize,
    pub material_instance_cache_hits: usize,
    pub material_instance_compiles: usize,
    pub skipped_unchanged_failures: usize,
}

pub struct ProjectMaterialCompileOutput {
    pub outputs: HashMap<AssetId, CompiledAssetOutput>,
    pub shader_library: ShaderLibrary,
    pub compilation_stamp: [u8; 32],
    pub stats: ProjectMaterialCompileStats,
}

struct AssetFailure {
    source_path: String,
    message: String,
}

fn metal_fingerprint_for_host(
    sorted_backends: &[ShaderBackend],
    has_inputs: bool,
) -> Result<Option<[u8; 32]>, ShaderLibraryBuildError> {
    if cfg!(target_os = "macos") && sorted_backends.contains(&ShaderBackend::Metal) && has_inputs {
        Ok(Some(metal_toolchain_fingerprint()?))
    } else {
        Ok(None)
    }
}

/// Compute the deterministic stamp covering the compiler version, public ABI,
/// backend selection, Metal toolchain fingerprint (when Metal is requested on
/// macOS with non-empty inputs), capability/editor-only flags, the surface
/// contracts, and the sorted project shader and material input set.
pub fn project_material_compiler_stamp(
    backends: &[ShaderBackend],
    allow_compute: bool,
    include_editor_only: bool,
    surface_contracts: Option<&SurfaceShaderContracts>,
    inputs: &[(AssetId, &str, [u8; 32])],
) -> Result<[u8; 32], ShaderLibraryBuildError> {
    let sorted_backends = sorted_unique_backends(backends)?;
    let metal_fingerprint = metal_fingerprint_for_host(&sorted_backends, !inputs.is_empty())?;
    Ok(compute_stamp(
        &sorted_backends,
        metal_fingerprint,
        allow_compute,
        include_editor_only,
        surface_contracts,
        inputs,
    ))
}

/// Compose, validate, compile, and cache every project `.wgsl` shader,
/// `MaterialShader`, and `MaterialInstance` in `request`, returning their
/// compiled outputs and assembled project [`ShaderLibrary`].
pub fn compile_project_materials(
    request: &ProjectMaterialCompileRequest<'_>,
) -> Result<ProjectMaterialCompileOutput, ShaderLibraryBuildError> {
    acacia_process_supervisor::check_cancellation(
        "compile project materials",
        request.deadline,
        request.should_cancel,
    )?;

    let sorted_backends = sorted_unique_backends(request.backends)?;
    validate_unique_inputs(request)?;

    let all_inputs = collect_stamp_inputs(request);
    let metal_fingerprint = metal_fingerprint_for_host(&sorted_backends, !all_inputs.is_empty())?;
    let compilation_stamp = compute_stamp(
        &sorted_backends,
        metal_fingerprint,
        request.allow_compute,
        request.include_editor_only,
        request.surface_contracts.as_ref(),
        &all_inputs,
    );

    let mut outputs = HashMap::new();
    let mut stats = ProjectMaterialCompileStats::default();

    if sorted_backends.is_empty() {
        for shader in request.shaders {
            outputs.insert(
                shader.asset_id,
                CompiledAssetOutput::BuildOnly {
                    input_sha256: shader.source_sha256,
                },
            );
        }
        for material in request.material_shaders.iter().chain(request.material_instances) {
            outputs.insert(
                material.asset_id,
                CompiledAssetOutput::BuildOnly {
                    input_sha256: material.raw_sha256,
                },
            );
        }
        return Ok(ProjectMaterialCompileOutput {
            outputs,
            shader_library: ShaderLibrary::new(),
            compilation_stamp,
            stats,
        });
    }

    let descriptors = materials::decode_material_shader_descriptors(request.material_shaders);
    let surfaces = SurfaceProviders::declared_by(
        descriptors.values().filter_map(|descriptor| descriptor.as_ref().ok()),
        request.surface_contracts,
    );
    let mut ordered_materials: Vec<_> = request.material_shaders.iter().collect();
    ordered_materials.sort_by_key(|input| input.asset_id.value());
    let declared = DeclaredInputs::declared_by(ordered_materials.into_iter().filter_map(|input| {
        let descriptor = descriptors[&input.asset_id].as_ref().ok()?;
        Some((input.virtual_path.as_str(), descriptor))
    }));
    let mut failures = Vec::new();
    let shaders_stage = shaders::compile_project_shaders(
        request,
        shaders::MaterialLists { surfaces, declared },
        &sorted_backends,
        metal_fingerprint,
        &mut outputs,
        &mut failures,
        &mut stats,
    )?;

    materials::compile_project_material_assets(
        request,
        &descriptors,
        &shaders_stage,
        &mut outputs,
        &mut failures,
        &mut stats,
    )?;

    if !request.isolate_failures && !failures.is_empty() {
        return Err(ShaderLibraryBuildError::Build(format_aggregated_failures(&failures)));
    }

    Ok(ProjectMaterialCompileOutput {
        outputs,
        shader_library: shaders_stage.shader_library,
        compilation_stamp,
        stats,
    })
}

fn sorted_unique_backends(backends: &[ShaderBackend]) -> Result<Vec<ShaderBackend>, ShaderLibraryBuildError> {
    let mut unique = BTreeSet::new();
    for &backend in backends {
        if !unique.insert(backend) {
            return Err(ShaderLibraryBuildError::Build(
                "shader backend selection contains duplicates".to_string(),
            ));
        }
    }
    let mut sorted: Vec<_> = unique.into_iter().collect();
    sorted.sort_by_key(|backend| backend.name());
    Ok(sorted)
}

fn validate_unique_inputs(request: &ProjectMaterialCompileRequest<'_>) -> Result<(), ShaderLibraryBuildError> {
    let mut asset_ids = BTreeSet::new();
    let mut shader_paths = BTreeSet::new();
    for shader in request.shaders {
        if !asset_ids.insert(shader.asset_id.value()) {
            return Err(ShaderLibraryBuildError::Build(format!(
                "project shader asset id '{}' is duplicated",
                shader.asset_id
            )));
        }
        if shader.virtual_path.is_empty() || !shader_paths.insert(shader.virtual_path.as_str()) {
            return Err(ShaderLibraryBuildError::Build(format!(
                "project shader path '{}' is empty or duplicated",
                shader.virtual_path
            )));
        }
    }
    for material in request.material_shaders {
        if !asset_ids.insert(material.asset_id.value()) {
            return Err(ShaderLibraryBuildError::Build(format!(
                "project material shader asset id '{}' is duplicated",
                material.asset_id
            )));
        }
    }
    for instance in request.material_instances {
        if !asset_ids.insert(instance.asset_id.value()) {
            return Err(ShaderLibraryBuildError::Build(format!(
                "project material instance asset id '{}' is duplicated",
                instance.asset_id
            )));
        }
    }
    Ok(())
}

fn collect_stamp_inputs<'a>(request: &'a ProjectMaterialCompileRequest<'a>) -> Vec<(AssetId, &'a str, [u8; 32])> {
    let mut inputs =
        Vec::with_capacity(request.shaders.len() + request.material_shaders.len() + request.material_instances.len());
    for shader in request.shaders {
        inputs.push((shader.asset_id, shader.virtual_path.as_str(), shader.source_sha256));
    }
    for material in request.material_shaders {
        inputs.push((material.asset_id, material.virtual_path.as_str(), material.raw_sha256));
    }
    for instance in request.material_instances {
        inputs.push((instance.asset_id, instance.virtual_path.as_str(), instance.raw_sha256));
    }
    inputs
}

fn compute_stamp(
    sorted_backends: &[ShaderBackend],
    metal_fingerprint: Option<[u8; 32]>,
    allow_compute: bool,
    include_editor_only: bool,
    surface_contracts: Option<&SurfaceShaderContracts>,
    inputs: &[(AssetId, &str, [u8; 32])],
) -> [u8; 32] {
    let mut sorted_inputs: Vec<(AssetId, &str, [u8; 32])> = inputs.to_vec();
    sorted_inputs.sort_by(|left, right| {
        left.0
            .value()
            .cmp(&right.0.value())
            .then_with(|| left.1.cmp(right.1))
            .then_with(|| left.2.cmp(&right.2))
    });

    let mut hasher = Sha256::new();
    sha256_hash_field(&mut hasher, b"acacia-project-materials-stamp-v1");
    sha256_hash_field(&mut hasher, &compiler_fingerprint());
    sha256_hash_field(&mut hasher, &material_compiler_fingerprint());
    sha256_hash_field(&mut hasher, &project_shader_abi_digest());
    sha256_hash_field(&mut hasher, &(sorted_backends.len() as u64).to_le_bytes());
    for backend in sorted_backends {
        sha256_hash_field(&mut hasher, backend.name().as_bytes());
    }
    if let Some(metal_fp) = metal_fingerprint {
        sha256_hash_field(&mut hasher, &metal_fp);
    } else {
        sha256_hash_field(&mut hasher, &[]);
    }
    sha256_hash_field(&mut hasher, &[u8::from(allow_compute)]);
    sha256_hash_field(&mut hasher, &[u8::from(include_editor_only)]);
    if let Some(contracts) = surface_contracts {
        sha256_hash_field(&mut hasher, &contracts.digest());
    } else {
        sha256_hash_field(&mut hasher, &[]);
    }
    sha256_hash_field(&mut hasher, &(sorted_inputs.len() as u64).to_le_bytes());
    for (asset_id, virtual_path, sha256) in sorted_inputs {
        sha256_hash_field(&mut hasher, acacia_core::engine::asset_id_as_bytes(&asset_id));
        sha256_hash_field(&mut hasher, virtual_path.as_bytes());
        sha256_hash_field(&mut hasher, &sha256);
    }
    hasher.finalize().into()
}

fn format_aggregated_failures(failures: &[AssetFailure]) -> String {
    if failures.len() == 1 {
        let failure = &failures[0];
        if failure.message.contains(&failure.source_path) {
            return failure.message.clone();
        }
        return format!("{}: {}", failure.source_path, failure.message);
    }
    let mut output = format!(
        "project shader and material compilation failed ({} errors):",
        failures.len()
    );
    for failure in failures {
        use std::fmt::Write as _;
        if failure.message.contains(&failure.source_path) {
            let _ = write!(&mut output, "\n  - {}", failure.message);
        } else {
            let _ = write!(&mut output, "\n  - {}: {}", failure.source_path, failure.message);
        }
    }
    output
}

#[cfg(test)]
#[path = "tests/project/mod.rs"]
mod tests;

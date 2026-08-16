mod ash;
mod metadata;
mod metal;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use acacia_gpu::ShaderArtifactPackage;
use acacia_rhi::{
    ArtifactFormatId, BackendId, ShaderAbiCore, ShaderAbiEntry, ShaderArtifact, ShaderDescriptor,
};
use acacia_rhi_wgpu::{encode_wgpu_backend_abi, WgpuBackendAbi, WgpuOverrideMap};
use acacia_shader::{ComposedVariant, ShaderAsset, ShaderLibrary};
use sha2::{Digest, Sha256};

use crate::{compose_project_shader, CrateRegistry, ProjectShaderSource, ENGINE_SHADER_REGISTRIES};

use metadata::{
    digest_nonzero, prepare_composed_variants, prepare_variants, shader_asset, PreparedVariant,
};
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
}

impl fmt::Display for ShaderBackend {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderLibraryBuildError {
    reason: String,
}

impl ShaderLibraryBuildError {
    fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl fmt::Display for ShaderLibraryBuildError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "shader library build failed: {}", self.reason)
    }
}

impl std::error::Error for ShaderLibraryBuildError {}

#[derive(Debug, Clone)]
pub struct BuiltProjectShader {
    pub library_key: String,
    pub asset: Option<ShaderAsset>,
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
    build_prepared_shader_library(variants, backends)
}

pub fn build_player_shader_library(
    engine_registries: &[CrateRegistry],
    project: &[ProjectShaderSource],
    content_variants: &[ComposedVariant],
    backends: &[ShaderBackend],
) -> Result<(ShaderLibrary, Vec<BuiltProjectShader>), ShaderLibraryBuildError> {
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
    let library = build_prepared_shader_library(variants, backends)?;
    built_project.sort_by(|left, right| left.library_key.cmp(&right.library_key));
    Ok((library, built_project))
}

fn build_prepared_shader_library(
    variants: Vec<PreparedVariant>,
    backends: &[ShaderBackend],
) -> Result<ShaderLibrary, ShaderLibraryBuildError> {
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
        Some(compile_metal_variants(&variants).map_err(ShaderLibraryBuildError::new)?)
    } else {
        None
    };

    let mut packages = Vec::with_capacity(variants.len());
    for (index, variant) in variants.iter().enumerate() {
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
mod tests {
    use super::*;
    use acacia_shader::ShaderVariantSet;

    const SOURCE: &str = r#"@compute @workgroup_size(1)
fn main() {}
"#;
    const SETS: &[ShaderVariantSet] = &[ShaderVariantSet {
        name: "package_fixture",
        root_path: "package_fixture.wgsl",
        root_source: SOURCE,
        includes: &[],
        define_sets: &[&[]],
    }];

    #[cfg(target_os = "macos")]
    const METAL_BINDING_SOURCE: &str = r#"@group(0) @binding(0)
var<storage, read_write> values: array<u32>;

@compute @workgroup_size(1)
fn main() {
    values[0] = values[0] + 1u;
}
"#;
    #[cfg(target_os = "macos")]
    const METAL_BINDING_SETS: &[ShaderVariantSet] = &[ShaderVariantSet {
        name: "metal_binding_fixture",
        root_path: "metal_binding_fixture.wgsl",
        root_source: METAL_BINDING_SOURCE,
        includes: &[],
        define_sets: &[&[]],
    }];

    #[test]
    fn wgpu_library_is_baked_and_round_trips() {
        let library = build_shader_library(&[("fixture", SETS)], &[ShaderBackend::Wgpu]).unwrap();
        assert_eq!(library.len(), 1);
        let encoded = library.encode().unwrap();
        let decoded = ShaderLibrary::decode(&encoded).unwrap();
        let package = decoded.iter().next().unwrap().1;
        assert!(package.artifact(BackendId::WGPU).is_some());
        assert!(package.artifact(BackendId::METAL).is_none());
        assert_eq!(package.entries()[0].stage, acacia_rhi::ShaderStage::Compute);
    }

    #[test]
    fn backend_selection_must_be_nonempty_and_unique() {
        assert!(build_shader_library(&[("fixture", SETS)], &[]).is_err());
        assert!(build_shader_library(
            &[("fixture", SETS)],
            &[ShaderBackend::Wgpu, ShaderBackend::Wgpu]
        )
        .is_err());
    }

    #[test]
    fn engine_wgpu_library_covers_the_validated_corpus() {
        let report = crate::validate_engine_corpus().unwrap();
        let library = build_engine_shader_library(&[ShaderBackend::Wgpu]).unwrap();
        assert_eq!(library.len(), report.total_variants);
        assert!(library
            .iter()
            .all(|(_, package)| package.artifact(BackendId::WGPU).is_some()));
    }

    #[test]
    fn artifact_digest_changes_with_backend_payload() {
        let first = artifact(
            BackendId::WGPU,
            ArtifactFormatId::WGPU_WGSL,
            Arc::from([1]),
            Arc::from([2]),
        );
        let second = artifact(
            BackendId::WGPU,
            ArtifactFormatId::WGPU_WGSL,
            Arc::from([3]),
            Arc::from([2]),
        );
        assert_ne!(first.digest, second.digest);
    }

    #[test]
    fn project_root_is_baked_and_include_stays_build_only() {
        let sources = [
            ProjectShaderSource {
                library_key: "project://root".to_string(),
                virtual_path: "assets/shaders/root.wgsl".to_string(),
                source: r#"#import "common.wgsl"
struct Parameters {
    multiplier: vec4<f32>,
}

@group(0) @binding(0)
var<storage, read_write> values: array<f32>;
@group(0) @binding(1)
var<uniform> parameters: Parameters;

@compute @workgroup_size(8, 2, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    values[id.x] = scale_value(values[id.x], parameters.multiplier.x);
}
"#
                .to_string(),
            },
            ProjectShaderSource {
                library_key: "project://common".to_string(),
                virtual_path: "assets/shaders/common.wgsl".to_string(),
                source: "fn scale_value(value: f32, multiplier: f32) -> f32 { return value * multiplier; }\n".to_string(),
            },
        ];

        let (library, built) =
            build_player_shader_library(&[], &sources, &[], &[ShaderBackend::Wgpu]).unwrap();
        let root = built
            .iter()
            .find(|shader| shader.library_key == "project://root")
            .unwrap();
        let include = built
            .iter()
            .find(|shader| shader.library_key == "project://common")
            .unwrap();
        assert!(include.asset.is_none());

        let asset = root.asset.as_ref().expect("entry-point root must be baked");
        assert!(library.package(asset.key()).is_ok());
        let metadata = asset.compute().expect("compute metadata must be reflected");
        assert_eq!(metadata.kernels()[0].name, "main");
        assert_eq!(metadata.kernels()[0].workgroup_size, [8, 2, 1]);
        assert_eq!(metadata.kernels()[0].bindings, vec![0, 1]);
        assert_eq!(metadata.storage_buffers()[0].name, "values");
        assert_eq!(metadata.uniform_buffers()[0].name, "parameters");
        assert_eq!(metadata.uniforms()[0].name, "multiplier");
        assert_eq!(metadata.uniform_size(), 16);

        let encoded = asset.encode().unwrap();
        assert_eq!(&encoded[..4], b"ACSA");
        assert!(!encoded
            .windows(b"@compute".len())
            .any(|window| window == b"@compute"));
        assert_eq!(ShaderAsset::decode(&encoded).unwrap(), *asset);
    }

    #[test]
    fn project_shader_paths_and_library_keys_must_be_unique() {
        let duplicate_key = [
            ProjectShaderSource {
                library_key: "project://same".to_string(),
                virtual_path: "a.wgsl".to_string(),
                source: SOURCE.to_string(),
            },
            ProjectShaderSource {
                library_key: "project://same".to_string(),
                virtual_path: "b.wgsl".to_string(),
                source: SOURCE.to_string(),
            },
        ];
        assert!(
            build_player_shader_library(&[], &duplicate_key, &[], &[ShaderBackend::Wgpu])
                .err()
                .expect("duplicate library key must fail")
                .to_string()
                .contains("library key")
        );

        let duplicate_path = [
            ProjectShaderSource {
                library_key: "project://a".to_string(),
                virtual_path: "same.wgsl".to_string(),
                source: SOURCE.to_string(),
            },
            ProjectShaderSource {
                library_key: "project://b".to_string(),
                virtual_path: "same.wgsl".to_string(),
                source: SOURCE.to_string(),
            },
        ];
        assert!(
            build_player_shader_library(&[], &duplicate_path, &[], &[ShaderBackend::Wgpu])
                .err()
                .expect("duplicate virtual path must fail")
                .to_string()
                .contains("shader path")
        );
    }

    #[test]
    fn project_compute_rejects_sampler_runtime_surface() {
        let project = [ProjectShaderSource {
            library_key: "project://sampler".to_string(),
            virtual_path: "assets/shaders/sampler.wgsl".to_string(),
            source: r#"@group(0) @binding(0) var source_sampler: sampler;
@group(0) @binding(1) var source_texture: texture_2d<f32>;

@compute @workgroup_size(1)
fn main() {
    _ = textureSampleLevel(source_texture, source_sampler, vec2<f32>(0.5), 0.0);
}
"#
            .to_string(),
        }];
        let error = build_player_shader_library(&[], &project, &[], &[ShaderBackend::Wgpu])
            .err()
            .expect("sampler-backed ComputeShader must fail");

        assert!(error.to_string().contains("unsupported binding 0"));
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn project_root_joins_the_shared_engine_metal_library() {
        let project = [ProjectShaderSource {
            library_key: "project://metal-compute".to_string(),
            virtual_path: "assets/shaders/metal-compute.wgsl".to_string(),
            source: SOURCE.to_string(),
        }];
        let (library, built) =
            build_player_shader_library(&[], &project, &[], &[ShaderBackend::Metal]).unwrap();
        let asset = built[0].asset.as_ref().unwrap();
        let project_package = library.package(asset.key()).unwrap();
        assert!(project_package.artifact(BackendId::WGPU).is_none());

        let first_payload = &library
            .iter()
            .next()
            .unwrap()
            .1
            .artifact(BackendId::METAL)
            .unwrap()
            .artifact
            .payload;
        assert!(library.iter().all(|(_, package)| Arc::ptr_eq(
            first_payload,
            &package.artifact(BackendId::METAL).unwrap().artifact.payload
        )));

        let decoded = ShaderLibrary::decode(&library.encode().unwrap()).unwrap();
        let decoded_first = &decoded
            .iter()
            .next()
            .unwrap()
            .1
            .artifact(BackendId::METAL)
            .unwrap()
            .artifact
            .payload;
        assert!(decoded.iter().all(|(_, package)| Arc::ptr_eq(
            decoded_first,
            &package.artifact(BackendId::METAL).unwrap().artifact.payload
        )));
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn metal_library_contains_only_metal_artifact() {
        let library =
            build_shader_library(&[("fixture", METAL_BINDING_SETS)], &[ShaderBackend::Metal])
                .unwrap();
        let encoded = library.encode().unwrap();
        let decoded = ShaderLibrary::decode(&encoded).unwrap();
        let package = decoded.iter().next().unwrap().1;
        let metal = package.artifact(BackendId::METAL).unwrap();
        assert!(!metal.artifact.payload.is_empty());
        assert!(package.artifact(BackendId::WGPU).is_none());
        let abi = acacia_rhi_metal::decode_metal_backend_abi(&metal.artifact.backend_abi).unwrap();
        assert_eq!(abi.shader.entry_points.len(), 1);
        assert_eq!(abi.shader.entry_points[0].extension.bindings.len(), 1);
    }

    #[test]
    #[ignore = "invokes the Apple Metal toolchain for the complete engine corpus"]
    #[cfg(target_os = "macos")]
    fn engine_metal_library_covers_the_validated_corpus() {
        let report = crate::validate_engine_corpus().unwrap();
        let library = build_engine_shader_library(&[ShaderBackend::Metal]).unwrap();
        assert_eq!(library.len(), report.total_variants);
        assert!(library
            .iter()
            .all(|(_, package)| package.artifact(BackendId::METAL).is_some()));
        let encoded = library.encode().unwrap();
        assert_eq!(
            ShaderLibrary::decode(&encoded).unwrap().len(),
            library.len()
        );
    }
}

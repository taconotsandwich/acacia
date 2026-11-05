use acacia_rhi::{ArtifactFormatId, BackendId, ShaderStage};
use acacia_shader::{ShaderLibrary, ShaderVariantSet};

use crate::{ShaderBackend, build_shader_library};

use super::SPIRV_MAGIC;

const SOURCE: &str = r#"@group(2) @binding(3)
var<storage, read_write> values: array<u32>;

@compute @workgroup_size(8, 2, 1)
fn compute_main() {
    values[0] = values[0] + 1u;
}

@vertex
fn vertex_main() -> @builtin(position) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
}

@fragment
fn fragment_main() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0, 0.0, 0.0, 1.0);
}
"#;
const SETS: &[ShaderVariantSet] = &[ShaderVariantSet {
    name: "ash_fixture",
    root_path: "ash_fixture.wgsl",
    root_source: SOURCE,
    includes: &[],
    define_sets: &[&[]],
}];

const OVERRIDE_SOURCE: &str = r#"override emitted_scale: f32 = 1.0;

@vertex
fn vertex_main() -> @builtin(position) vec4<f32> {
    return vec4<f32>(emitted_scale, 0.0, 0.0, 1.0);
}
"#;
const OVERRIDE_SETS: &[ShaderVariantSet] = &[ShaderVariantSet {
    name: "ash_override_fixture",
    root_path: "ash_override_fixture.wgsl",
    root_source: OVERRIDE_SOURCE,
    includes: &[],
    define_sets: &[&[]],
}];

#[test]
fn ash_reflection_covers_the_engine_shader_corpus() {
    let report = crate::validate_engine_corpus().unwrap();
    let library = crate::build_engine_shader_library(&[ShaderBackend::Ash]).unwrap();
    assert_eq!(library.len(), report.total_variants);
    for (_, package) in library.iter() {
        let artifact = package.artifact(BackendId::VULKAN).unwrap();
        let abi = acacia_rhi_ash::decode_ash_backend_abi(&artifact.artifact.backend_abi).unwrap();
        assert_eq!(abi.reflection.entries.len(), package.entries().len());
    }
}

#[test]
fn ash_library_contains_spirv_and_decodable_metadata() {
    let library = build_shader_library(&[("fixture", SETS)], &[ShaderBackend::Ash]).unwrap();
    let package = library.iter().next().unwrap().1;
    let ash = package.artifact(BackendId::VULKAN).unwrap();
    assert_eq!(ash.artifact.format, ArtifactFormatId::SPIR_V);
    assert!(package.artifact(BackendId::WGPU).is_none());
    assert!(ash.artifact.payload.starts_with(&SPIRV_MAGIC));

    let abi = acacia_rhi_ash::decode_ash_backend_abi(&ash.artifact.backend_abi).unwrap();
    assert_eq!(abi.shader.interface_digest, ash.interface_digest);
    assert_eq!(abi.shader.entry_points.len(), package.entries().len());
    let compute = abi
        .shader
        .entry_points
        .iter()
        .find(|entry| entry.stage == ShaderStage::Compute)
        .unwrap();
    assert_eq!(compute.extension.workgroup_size, Some([8, 2, 1]));
    assert_eq!(compute.extension.bindings.len(), 1);
    let binding = compute.extension.bindings[0];
    assert_eq!(binding.descriptor_set, binding.group);
    assert_eq!(binding.descriptor_binding, binding.binding);
    let compute_index = abi
        .shader
        .entry_points
        .iter()
        .position(|entry| entry.id == compute.id)
        .unwrap();
    let reflected = &abi.reflection.entries[compute_index];
    assert_eq!(reflected.bindings.len(), 1);
    assert!(matches!(
        reflected.bindings[0].ty,
        acacia_rhi_ash::ShaderBindingType::Buffer {
            ty: acacia_rhi::BufferBindingType::Storage { read_only: false },
            minimum_size: 4,
        }
    ));
    use sha2::{Digest, Sha256};
    assert_eq!(
        abi.reflection.payload_digest,
        <[u8; 32]>::from(Sha256::digest(&ash.artifact.payload))
    );
    assert!(abi.reflection.required_features.is_empty());

    for stage in [ShaderStage::Vertex, ShaderStage::Fragment] {
        let entry = abi
            .shader
            .entry_points
            .iter()
            .find(|entry| entry.stage == stage)
            .unwrap();
        assert_eq!(entry.extension.workgroup_size, None);
        assert_eq!(entry.extension.workgroup_memory_size, 0);
    }
    let fragment_index = abi
        .shader
        .entry_points
        .iter()
        .position(|entry| entry.stage == ShaderStage::Fragment)
        .unwrap();
    let output = &abi.reflection.entries[fragment_index].interface.outputs[0];
    assert_eq!(output.location, 0);
    assert_eq!(output.ty.scalar, acacia_rhi_ash::ShaderScalar::F32);
    assert_eq!(output.ty.components, 4);
}

#[test]
fn wgpu_and_ash_artifacts_survive_library_round_trip() {
    let library = build_shader_library(
        &[("fixture", SETS)],
        &[ShaderBackend::Wgpu, ShaderBackend::Ash],
    )
    .unwrap();
    let package = library.iter().next().unwrap().1;
    assert_eq!(package.artifacts().len(), 2);
    assert!(package.artifact(BackendId::WGPU).is_some());
    assert!(package.artifact(BackendId::VULKAN).is_some());

    let encoded = library.encode().unwrap();
    let decoded = ShaderLibrary::decode(&encoded).unwrap();
    let package = decoded.iter().next().unwrap().1;
    assert_eq!(package.artifacts().len(), 2);
    assert!(package.artifact(BackendId::WGPU).is_some());
    assert!(package.artifact(BackendId::VULKAN).is_some());
}

#[test]
fn ash_rejects_unexpanded_pipeline_overrides() {
    let error = build_shader_library(&[("fixture", OVERRIDE_SETS)], &[ShaderBackend::Ash])
        .err()
        .expect("Ash must reject unresolved overrides");
    assert!(error.to_string().contains("override"));
}

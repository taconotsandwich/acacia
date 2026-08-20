
use acacia_rhi::{
    ArtifactFormatId, BackendId, ShaderAbiCore, ShaderAbiEntry, ShaderArtifact, ShaderEntryPointId,
    ShaderStage,
};

use super::*;
use crate::{encode_wgpu_backend_abi, WgpuOverrideMap};

const SOURCE: &str = r#"
override emitted_scale: f32 = 1.0;
@group(0) @binding(4) var<uniform> emitted_input: vec4<f32>;

@vertex
fn emitted_vertex() -> @builtin(position) vec4<f32> {
    return vec4<f32>(emitted_scale + emitted_input.x, 0.0, 0.0, 1.0);
}
"#;

const IMMEDIATE_SOURCE: &str = r#"
struct ImmediateData {
    position: vec4<f32>,
}

var<immediate> immediate_data: ImmediateData;

@vertex
fn emitted_vertex() -> @builtin(position) vec4<f32> {
    return immediate_data.position;
}
"#;

fn fixture_descriptor() -> ShaderDescriptor {
    let interface_digest = [9; 32];
    let abi = WgpuBackendAbi {
        shader: ShaderAbiCore {
            interface_digest,
            entry_points: vec![ShaderAbiEntry {
                id: ShaderEntryPointId::new(1, 1).unwrap(),
                stage: ShaderStage::Vertex,
                emitted_symbol: "emitted_vertex".to_string(),
                extension: (),
            }],
        },
        overrides: vec![WgpuOverrideMap {
            logical_id: 12,
            emitted_name: "emitted_scale".to_string(),
        }],
        immediate_data_size: 0,
        immediate_stages: ShaderStages::empty(),
    };
    ShaderDescriptor {
        label: None,
        package_digest: [1; 32],
        artifact_digest: [2; 32],
        interface_digest,
        artifact: ShaderArtifact {
            backend: BackendId::WGPU,
            format: ArtifactFormatId::WGPU_WGSL,
            payload: SOURCE.as_bytes().into(),
            backend_abi: encode_wgpu_backend_abi(&abi).unwrap().into(),
        },
    }
}

fn validate(descriptor: &ShaderDescriptor, source: &str) -> RhiResult<ShaderMetadata> {
    validate_shader_artifact(descriptor, source, naga::valid::Capabilities::all())
}

#[test]
fn validates_exact_wgsl_abi() {
    let descriptor = fixture_descriptor();
    let metadata = validate(&descriptor, SOURCE).unwrap();
    assert_eq!(metadata.override_types, [PipelineConstantType::F32]);
    assert_eq!(
        metadata.entry_interfaces[0].bindings[0].key,
        crate::shader_reflection::ShaderBindingKey {
            group: 0,
            binding: 4,
        }
    );
}

#[test]
fn validates_reflected_immediate_size_and_stage_use() {
    let mut descriptor = fixture_descriptor();
    let mut abi = decode_wgpu_backend_abi(&descriptor.artifact.backend_abi).unwrap();
    abi.overrides.clear();
    abi.immediate_data_size = 16;
    abi.immediate_stages = ShaderStages::VERTEX;
    descriptor.artifact.payload = IMMEDIATE_SOURCE.as_bytes().into();
    descriptor.artifact.backend_abi = encode_wgpu_backend_abi(&abi).unwrap().into();
    assert!(validate(&descriptor, IMMEDIATE_SOURCE).is_ok());

    abi.immediate_data_size = 32;
    descriptor.artifact.backend_abi = encode_wgpu_backend_abi(&abi).unwrap().into();
    assert!(validate(&descriptor, IMMEDIATE_SOURCE).is_err());
}

#[test]
fn rejects_interface_and_entry_mismatches() {
    let mut descriptor = fixture_descriptor();
    descriptor.interface_digest = [8; 32];
    assert!(validate(&descriptor, SOURCE).is_err());

    let mut descriptor = fixture_descriptor();
    descriptor.artifact.payload = SOURCE
        .replace("emitted_vertex", "renamed")
        .into_bytes()
        .into();
    let source = std::str::from_utf8(&descriptor.artifact.payload).unwrap();
    assert!(validate(&descriptor, source).is_err());
}

#[test]
fn rejects_override_stage_and_immediate_mismatches() {
    let mut descriptor = fixture_descriptor();
    descriptor.artifact.payload = SOURCE
        .replace("emitted_scale", "renamed_scale")
        .into_bytes()
        .into();
    let source = std::str::from_utf8(&descriptor.artifact.payload).unwrap();
    assert!(validate(&descriptor, source).is_err());

    let mut descriptor = fixture_descriptor();
    let mut abi = decode_wgpu_backend_abi(&descriptor.artifact.backend_abi).unwrap();
    abi.shader.entry_points[0].stage = ShaderStage::Fragment;
    descriptor.artifact.backend_abi = encode_wgpu_backend_abi(&abi).unwrap().into();
    assert!(validate(&descriptor, SOURCE).is_err());
}

#[test]
fn rejects_zero_identity_digests() {
    for field in 0..3 {
        let mut descriptor = fixture_descriptor();
        match field {
            0 => descriptor.package_digest = [0; 32],
            1 => descriptor.artifact_digest = [0; 32],
            _ => descriptor.interface_digest = [0; 32],
        }
        assert!(validate(&descriptor, SOURCE).is_err());
    }
}

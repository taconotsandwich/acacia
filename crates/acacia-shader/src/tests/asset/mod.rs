use std::collections::BTreeSet;

#[cfg(feature = "compute")]
use acacia_gpu::{ComputeKernelDescriptor, ComputeStorageBufferLayout, ComputeUniformField, ComputeUniformLayout};

use super::*;

fn fixture() -> Shader {
    let key = VariantKey::new("project://shader", BTreeSet::new());
    #[cfg(not(feature = "compute"))]
    {
        crate::engine::new_shader(key)
    }
    #[cfg(feature = "compute")]
    {
        crate::engine::new_shader_with_compute(
            key,
            ComputeShaderMetadata::new(
                vec![ComputeKernelDescriptor {
                    name: "main".to_string(),
                    workgroup_size: [8, 4, 1],
                    bindings: vec![0],
                }],
                Vec::new(),
                vec![ComputeStorageBufferLayout {
                    name: "values".to_string(),
                    binding: 0,
                    read_only: false,
                }],
                Vec::new(),
                Vec::new(),
                0,
            )
            .unwrap(),
        )
    }
}

#[test]
fn baked_shader_asset_round_trips() {
    let asset = fixture();
    assert_eq!(
        crate::engine::decode_shader(&crate::engine::encode_shader(&asset).unwrap()).unwrap(),
        asset
    );
}

#[test]
fn decoder_rejects_unsupported_version() {
    let mut encoded = crate::engine::encode_shader(&fixture()).unwrap();
    let version = crate::SHADER_ASSET_VERSION;
    let unsupported = version + 1;
    encoded[4..8].copy_from_slice(&unsupported.to_le_bytes());
    assert_eq!(
        crate::engine::decode_shader(&encoded).unwrap_err().to_string(),
        format!("invalid baked shader asset: shader asset: unsupported version {unsupported}; expected {version}")
    );
}

#[test]
fn raw_wgsl_is_not_a_baked_shader_asset() {
    assert!(crate::engine::decode_shader(b"@compute fn main() {}").is_err());
}

#[cfg(not(feature = "compute"))]
#[test]
fn base_decoder_rejects_compute_metadata() {
    let mut encoded = crate::engine::encode_shader(&fixture()).unwrap();
    *encoded.last_mut().unwrap() = 1;
    let error = crate::engine::decode_shader(&encoded).unwrap_err();
    assert!(error.to_string().contains("compute capability"));
}

#[cfg(feature = "compute")]
#[test]
fn overlapping_uniform_metadata_is_rejected() {
    let error = ComputeShaderMetadata::new(
        vec![ComputeKernelDescriptor {
            name: "main".to_string(),
            workgroup_size: [1, 1, 1],
            bindings: vec![0],
        }],
        vec![
            ComputeUniformField {
                name: "first".to_string(),
                offset: 0,
                size: 8,
            },
            ComputeUniformField {
                name: "second".to_string(),
                offset: 4,
                size: 8,
            },
        ],
        Vec::new(),
        vec![ComputeUniformLayout {
            name: "parameters".to_string(),
            binding: 0,
        }],
        Vec::new(),
        16,
    )
    .unwrap_err();

    assert_eq!(
        error,
        acacia_gpu::ComputeShaderPackageError::OverlappingUniforms {
            first: "first".to_string(),
            second: "second".to_string(),
        }
    );
}

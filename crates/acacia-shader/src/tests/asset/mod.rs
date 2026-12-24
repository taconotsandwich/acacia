use std::collections::BTreeSet;

#[cfg(feature = "compute")]
use acacia_gpu::{
    ComputeKernelDescriptor, ComputeStorageBufferLayout, ComputeStorageTextureLayout, ComputeUniformField,
    ComputeUniformLayout, TextureFormat,
};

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
                    bindings: vec![0, 1],
                }],
                Vec::new(),
                vec![ComputeStorageBufferLayout {
                    name: "values".to_string(),
                    binding: 0,
                    read_only: false,
                }],
                Vec::new(),
                Vec::new(),
                vec![ComputeStorageTextureLayout {
                    name: "image".to_string(),
                    binding: 1,
                    format: TextureFormat::Rgba16Float,
                }],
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

/// The byte of the fixture's storage texture format: the last field before
/// the eight bytes of the uniform data size.
#[cfg(feature = "compute")]
fn storage_texture_format_byte(encoded: &mut [u8]) -> &mut u8 {
    let index = encoded.len() - 9;
    &mut encoded[index]
}

#[cfg(feature = "compute")]
#[test]
fn baked_shader_asset_keeps_the_storage_texture_format() {
    let mut encoded = crate::engine::encode_shader(&fixture()).unwrap();
    assert_eq!(
        *storage_texture_format_byte(&mut encoded),
        TextureFormat::Rgba16Float as u8
    );

    *storage_texture_format_byte(&mut encoded) = TextureFormat::R32Float as u8;
    let decoded = crate::engine::decode_shader(&encoded).unwrap();
    let compute = crate::engine::shader_compute(&decoded).unwrap();
    assert_eq!(
        compute.storage_textures(),
        [ComputeStorageTextureLayout {
            name: "image".to_string(),
            binding: 1,
            format: TextureFormat::R32Float,
        }]
    );
}

#[cfg(feature = "compute")]
#[test]
fn decoder_rejects_an_unknown_storage_texture_format() {
    let mut encoded = crate::engine::encode_shader(&fixture()).unwrap();
    *storage_texture_format_byte(&mut encoded) = 12;
    assert_eq!(
        crate::engine::decode_shader(&encoded).unwrap_err().to_string(),
        "invalid baked shader asset: invalid storage texture format 12"
    );
}

#[cfg(feature = "compute")]
#[test]
fn decoder_rejects_a_storage_texture_format_without_storage_use() {
    let mut encoded = crate::engine::encode_shader(&fixture()).unwrap();
    *storage_texture_format_byte(&mut encoded) = TextureFormat::Rgba8UnormSrgb as u8;
    let error = crate::engine::decode_shader(&encoded).unwrap_err().to_string();
    assert!(
        error.contains("compute storage texture 'image' has format Rgba8UnormSrgb"),
        "{error}"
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

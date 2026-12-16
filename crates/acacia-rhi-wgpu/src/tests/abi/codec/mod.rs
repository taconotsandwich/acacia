use super::*;

fn fixture() -> WgpuBackendAbi {
    WgpuBackendAbi {
        shader: ShaderAbiCore {
            interface_digest: [7; 32],
            entry_points: vec![
                ShaderAbiEntry {
                    id: ShaderEntryPointId::new(1, 2).unwrap(),
                    stage: ShaderStage::Vertex,
                    emitted_symbol: "vertex_main".to_string(),
                    extension: (),
                },
                ShaderAbiEntry {
                    id: ShaderEntryPointId::new(1, 3).unwrap(),
                    stage: ShaderStage::Compute,
                    emitted_symbol: "compute_main".to_string(),
                    extension: (),
                },
            ],
        },
        overrides: vec![
            WgpuOverrideMap {
                logical_id: 0,
                emitted_name: "first_override".to_string(),
            },
            WgpuOverrideMap {
                logical_id: 9,
                emitted_name: "second_override".to_string(),
            },
        ],
        immediate_data_size: 16,
        immediate_stages: ShaderStages::VERTEX | ShaderStages::COMPUTE,
    }
}

#[test]
fn codec_round_trips_canonical_abi() {
    let expected = fixture();
    let encoded = encode_wgpu_backend_abi(&expected).unwrap();
    assert_eq!(&encoded[8..10], &WGPU_API_MAJOR.to_le_bytes());
    assert_eq!(decode_wgpu_backend_abi(&encoded).unwrap(), expected);
}

#[test]
fn decoder_rejects_unsupported_version() {
    let mut encoded = encode_wgpu_backend_abi(&fixture()).unwrap();
    let unsupported = WGPU_SHADER_ABI_VERSION + 1;
    encoded[4..8].copy_from_slice(&unsupported.to_le_bytes());
    assert_eq!(
        decode_wgpu_backend_abi(&encoded).unwrap_err(),
        WgpuAbiError::UnsupportedVersion {
            actual: unsupported,
            expected: WGPU_SHADER_ABI_VERSION,
        }
    );
}

#[test]
fn decoder_rejects_wrong_api_reserved_and_trailing_bytes() {
    let encoded = encode_wgpu_backend_abi(&fixture()).unwrap();
    let mut wrong_api = encoded.clone();
    wrong_api[8..10].copy_from_slice(&u16::MAX.to_le_bytes());
    assert_eq!(
        decode_wgpu_backend_abi(&wrong_api).unwrap_err(),
        WgpuAbiError::UnsupportedApiMajor {
            actual: u16::MAX,
            expected: WGPU_API_MAJOR,
        }
    );
    let mut reserved = encoded.clone();
    reserved[10] = 1;
    assert_eq!(
        decode_wgpu_backend_abi(&reserved).unwrap_err(),
        WgpuAbiError::NonZeroReservedField {
            field: "header reserved field",
        }
    );
    let mut trailing = encoded;
    trailing.push(0);
    assert_eq!(
        decode_wgpu_backend_abi(&trailing).unwrap_err(),
        WgpuAbiError::TrailingBytes { remaining: 1 }
    );
}

#[test]
fn encoder_rejects_noncanonical_and_inconsistent_abi() {
    use std::error::Error;

    let mut abi = fixture();
    abi.shader.entry_points.reverse();
    let order_err = encode_wgpu_backend_abi(&abi).unwrap_err();
    assert!(matches!(
        order_err,
        WgpuAbiError::InvalidShaderAbi(acacia_rhi::ShaderAbiValidationError::EntryPointIdsNotStrictlyIncreasing { .. })
    ));
    assert!(
        order_err
            .source()
            .and_then(|source| source.downcast_ref::<acacia_rhi::ShaderAbiValidationError>())
            .is_some()
    );
    let mut abi = fixture();
    abi.immediate_stages = ShaderStages::FRAGMENT;
    assert_eq!(
        encode_wgpu_backend_abi(&abi).unwrap_err(),
        WgpuAbiError::ImmediateDataStageNotPresent {
            immediate_stages: ShaderStages::FRAGMENT,
            present_stages: ShaderStages::VERTEX | ShaderStages::COMPUTE,
        }
    );
    let mut abi = fixture();
    abi.shader.entry_points.clear();
    assert_eq!(
        encode_wgpu_backend_abi(&abi).unwrap_err(),
        WgpuAbiError::InvalidShaderAbi(acacia_rhi::ShaderAbiValidationError::NoEntryPoints)
    );
}

#[test]
fn encoder_rejects_invalid_and_reserved_wgsl_names() {
    for name in ["", "has space", "fn", "_", "__reserved", "9starts_with_digit"] {
        let mut abi = fixture();
        abi.shader.entry_points[0].emitted_symbol = name.to_string();
        let error = encode_wgpu_backend_abi(&abi).unwrap_err();
        if name.is_empty() {
            assert_eq!(
                error,
                WgpuAbiError::InvalidShaderAbi(acacia_rhi::ShaderAbiValidationError::EmptyEmittedSymbol {
                    id: ShaderEntryPointId::new(1, 2).unwrap(),
                })
            );
        } else {
            assert_eq!(
                error,
                WgpuAbiError::InvalidWgslIdentifier {
                    field: "entry point emitted name",
                    name: name.to_string(),
                }
            );
        }
    }
}

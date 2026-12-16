use super::*;

fn fixture() -> MetalBackendAbi {
    MetalBackendAbi {
        target: MetalTarget {
            platform: MetalTargetPlatform::MacOs,
            environment: MetalTargetEnvironment::Native,
            minimum_os_version: [14, 0, 0],
        },
        shader: ShaderAbi {
            interface_digest: [7; 32],
            entry_points: vec![ShaderAbiEntry {
                id: ShaderEntryPointId::new(1, 2).unwrap(),
                stage: ShaderStage::Compute,
                emitted_symbol: "main_0123".to_string(),
                extension: MetalEntryPointExtension {
                    logical_entry_point: "main".to_string(),
                    workgroup_size: Some([8, 4, 1]),
                    workgroup_memory_size: 32,
                    threadgroup_memory_lengths: vec![32],
                    immediate_data_size: Some(16),
                    sizes_buffer_slot: Some(1),
                    immediates_buffer_slot: Some(2),
                    bindings: vec![MetalBindingMap {
                        group: 0,
                        binding: 0,
                        buffer: Some(0),
                        texture: None,
                        sampler: None,
                    }],
                    sized_bindings: vec![MetalSizedBinding { group: 0, binding: 0 }],
                    buffer_binding_requirements: vec![MetalBufferBindingRequirement {
                        group: 0,
                        binding: 0,
                        minimum_size: 64,
                    }],
                    function_constant_ids: vec![3, 9],
                    baked_constants: vec![PipelineConstant {
                        id: 11,
                        value: PipelineConstantValue::Bool(true),
                    }],
                },
            }],
        },
    }
}

#[test]
fn codec_round_trips_canonical_abi() {
    let expected = fixture();
    let encoded = encode_metal_backend_abi(&expected).unwrap();
    let decoded = decode_metal_backend_abi(&encoded).unwrap();
    assert_eq!(encode_metal_backend_abi(&decoded).unwrap(), encoded);
    assert_eq!(decoded, expected);
}

#[test]
fn decoder_rejects_unsupported_version() {
    let mut encoded = encode_metal_backend_abi(&fixture()).unwrap();
    let unsupported = VERSION + 1;
    encoded[4..8].copy_from_slice(&unsupported.to_le_bytes());
    assert_eq!(
        decode_metal_backend_abi(&encoded).unwrap_err(),
        MetalAbiError::UnsupportedVersion {
            actual: unsupported,
            expected: VERSION,
        }
    );
}

#[test]
fn codec_round_trips_final_entry_with_only_a_binding_collection() {
    let mut expected = fixture();
    let entry = &mut expected.shader.entry_points[0];
    entry.stage = ShaderStage::Vertex;
    let extension = &mut entry.extension;
    extension.workgroup_size = None;
    extension.workgroup_memory_size = 0;
    extension.threadgroup_memory_lengths.clear();
    extension.immediate_data_size = None;
    extension.sizes_buffer_slot = None;
    extension.immediates_buffer_slot = None;
    extension.bindings[0].buffer = None;
    extension.bindings[0].texture = Some(0);
    extension.sized_bindings.clear();
    extension.buffer_binding_requirements.clear();
    extension.function_constant_ids.clear();
    extension.baked_constants.clear();

    let encoded = encode_metal_backend_abi(&expected).unwrap();
    assert_eq!(decode_metal_backend_abi(&encoded).unwrap(), expected);
}

#[test]
fn codec_accepts_a_mapped_buffer_with_no_size_requirement_of_its_own() {
    let mut expected = fixture();
    let extension = &mut expected.shader.entry_points[0].extension;
    extension.bindings.push(MetalBindingMap {
        group: 0,
        binding: 1,
        buffer: Some(3),
        texture: None,
        sampler: None,
    });
    assert!(
        !extension.buffer_binding_requirements.is_empty(),
        "the surviving requirements must be a nonempty strict subset of the buffer map"
    );
    assert!(
        !extension
            .buffer_binding_requirements
            .iter()
            .any(|requirement| (requirement.group, requirement.binding) == (0, 1)),
        "the argument buffer must occupy a mapped slot without a size requirement"
    );

    let encoded = encode_metal_backend_abi(&expected).unwrap();
    assert_eq!(decode_metal_backend_abi(&encoded).unwrap(), expected);
}

#[test]
fn encoder_rejects_a_buffer_binding_requirement_for_an_unmapped_buffer() {
    let mut abi = fixture();
    let entry = abi.shader.entry_points[0].id;
    abi.shader.entry_points[0]
        .extension
        .buffer_binding_requirements
        .push(MetalBufferBindingRequirement {
            group: 0,
            binding: 1,
            minimum_size: 32,
        });

    assert_eq!(
        encode_metal_backend_abi(&abi).unwrap_err(),
        MetalAbiError::UnmappedBufferBindingRequirement {
            entry,
            group: 0,
            binding: 1,
        }
    );
}

#[test]
fn decoder_rejects_trailing_bytes() {
    let mut encoded = encode_metal_backend_abi(&fixture()).unwrap();
    encoded.push(0);
    assert_eq!(
        decode_metal_backend_abi(&encoded).unwrap_err(),
        MetalAbiError::TrailingBytes { remaining: 1 }
    );
}

#[test]
fn encoder_rejects_noncanonical_maps_and_baked_constants() {
    let mut abi = fixture();
    let entry = abi.shader.entry_points[0].id;
    abi.shader.entry_points[0].extension.bindings.push(MetalBindingMap {
        group: 0,
        binding: 0,
        buffer: None,
        texture: Some(0),
        sampler: None,
    });
    assert_eq!(
        encode_metal_backend_abi(&abi).unwrap_err(),
        MetalAbiError::BindingMapsNotCanonicalOrder {
            entry,
            previous: (0, 0),
            current: (0, 0),
        }
    );

    let mut abi = fixture();
    abi.shader.entry_points[0].extension.function_constant_ids.push(11);
    assert_eq!(
        encode_metal_backend_abi(&abi).unwrap_err(),
        MetalAbiError::BakedConstantOverlapsFunctionConstant { entry, id: 11 }
    );

    let mut abi = fixture();
    abi.shader.entry_points[0].extension.baked_constants[0].value = PipelineConstantValue::F32(f32::NAN);
    assert_eq!(
        encode_metal_backend_abi(&abi).unwrap_err(),
        MetalAbiError::NonFiniteBakedConstant { entry, id: 11 }
    );
}

#[test]
fn codec_round_trips_a_sized_member_the_entry_point_does_not_bind() {
    let mut expected = fixture();
    let extension = &mut expected.shader.entry_points[0].extension;
    extension
        .sized_bindings
        .push(MetalSizedBinding { group: 0, binding: 1 });

    let encoded = encode_metal_backend_abi(&expected).unwrap();
    assert_eq!(decode_metal_backend_abi(&encoded).unwrap(), expected);
}

#[test]
fn encoder_rejects_a_sized_member_mapped_to_a_texture() {
    let mut abi = fixture();
    let entry = abi.shader.entry_points[0].id;
    let extension = &mut abi.shader.entry_points[0].extension;
    extension.bindings.push(MetalBindingMap {
        group: 0,
        binding: 1,
        buffer: None,
        texture: Some(0),
        sampler: None,
    });
    extension
        .sized_bindings
        .push(MetalSizedBinding { group: 0, binding: 1 });

    assert_eq!(
        encode_metal_backend_abi(&abi).unwrap_err(),
        MetalAbiError::SizedBindingReferencesNonBuffer {
            entry,
            group: 0,
            binding: 1,
        }
    );
}

#[test]
fn encoder_preserves_common_shader_abi_error_as_source() {
    use std::error::Error;

    let mut abi = fixture();
    abi.shader.interface_digest = [0; 32];
    let error = encode_metal_backend_abi(&abi).unwrap_err();
    assert_eq!(
        error,
        MetalAbiError::InvalidShaderAbi(acacia_rhi::ShaderAbiValidationError::ZeroInterfaceDigest)
    );
    assert!(
        error
            .source()
            .and_then(|source| source.downcast_ref::<acacia_rhi::ShaderAbiValidationError>())
            .is_some()
    );
}

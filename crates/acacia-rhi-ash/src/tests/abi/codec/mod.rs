use super::*;

const HEADER_RESERVED_OFFSET: usize = 18;
const ENTRY_COUNT_OFFSET: usize = 52;
const FIRST_ENTRY_OFFSET: usize = 56;
const ENTRY_STAGE_OFFSET: usize = FIRST_ENTRY_OFFSET + 16;
const ENTRY_FLAGS_OFFSET: usize = FIRST_ENTRY_OFFSET + 17;
const ENTRY_RESERVED_OFFSET: usize = FIRST_ENTRY_OFFSET + 18;
const BINDING_COUNT_OFFSET: usize = FIRST_ENTRY_OFFSET + 40;
const EMITTED_SYMBOL_LENGTH_OFFSET: usize = FIRST_ENTRY_OFFSET + 56;
const FIRST_BINDING_OFFSET: usize = FIRST_ENTRY_OFFSET + 58 + 4;
const FIRST_SIZED_BINDING_OFFSET: usize = FIRST_BINDING_OFFSET + (2 * BINDING_SIZE);
const FIRST_BUFFER_BINDING_REQUIREMENT_OFFSET: usize = FIRST_SIZED_BINDING_OFFSET + (2 * SIZED_BINDING_SIZE);
const FIRST_BAKED_CONSTANT_OFFSET: usize =
    FIRST_BUFFER_BINDING_REQUIREMENT_OFFSET + (2 * BUFFER_BINDING_REQUIREMENT_SIZE);

fn fixture() -> AshBackendAbi {
    AshBackendAbi {
        reflection: crate::VulkanShaderReflection {
            payload_digest: [8; 32],
            entries: vec![crate::VulkanEntryReflection {
                bindings: [(0, 0, 64), (3, 4, 128)]
                    .map(|(descriptor_set, binding, minimum_size)| crate::ShaderBinding {
                        key: crate::ShaderBindingKey {
                            descriptor_set,
                            binding,
                        },
                        array: acacia_rhi::ShaderBindingArray::None,
                        ty: acacia_rhi::ShaderBindingType::Buffer {
                            ty: acacia_rhi::BufferBindingType::Uniform,
                            minimum_size,
                        },
                    })
                    .to_vec(),
                ..Default::default()
            }],
            ..Default::default()
        },
        target: VulkanTarget {
            api_version: [1, 1, 0],
            spirv_version: [1, 3],
        },
        shader: ShaderAbi {
            interface_digest: [7; 32],
            entry_points: vec![ShaderAbiEntry {
                id: ShaderEntryPointId::new(1, 2).unwrap(),
                stage: ShaderStage::Compute,
                emitted_symbol: "main".to_string(),
                extension: VulkanEntryPointExtension {
                    workgroup_size: Some([8, 4, 1]),
                    workgroup_memory_size: 32,
                    push_constant_size: Some(16),
                    bindings: vec![
                        VulkanBindingMap {
                            group: 0,
                            binding: 0,
                            descriptor_set: 0,
                            descriptor_binding: 0,
                        },
                        VulkanBindingMap {
                            group: 1,
                            binding: 2,
                            descriptor_set: 3,
                            descriptor_binding: 4,
                        },
                    ],
                    sized_bindings: vec![
                        VulkanSizedBinding { group: 0, binding: 0 },
                        VulkanSizedBinding { group: 1, binding: 2 },
                    ],
                    buffer_binding_requirements: vec![
                        VulkanBufferBindingRequirement {
                            group: 0,
                            binding: 0,
                            minimum_size: 64,
                        },
                        VulkanBufferBindingRequirement {
                            group: 1,
                            binding: 2,
                            minimum_size: 128,
                        },
                    ],
                    baked_constants: vec![
                        PipelineConstant {
                            id: 11,
                            value: PipelineConstantValue::Bool(true),
                        },
                        PipelineConstant {
                            id: 12,
                            value: PipelineConstantValue::F32(2.5),
                        },
                    ],
                },
            }],
        },
    }
}

fn two_entry_fixture() -> AshBackendAbi {
    let mut abi = fixture();
    let mut second = abi.shader.entry_points[0].clone();
    second.id = ShaderEntryPointId::new(1, 3).unwrap();
    second.emitted_symbol = "second".to_string();
    abi.shader.entry_points.push(second);
    abi.reflection.entries.push(abi.reflection.entries[0].clone());
    abi
}

fn assert_encoder_rejects(abi: &AshBackendAbi) {
    assert!(encode_ash_backend_abi(abi).is_err());
}

fn assert_decoder_rejects(bytes: &[u8]) {
    assert!(decode_ash_backend_abi(bytes).is_err());
}

fn swap_records(bytes: &mut [u8], left: usize, right: usize, length: usize) {
    let left_record = bytes[left..left + length].to_vec();
    let right_record = bytes[right..right + length].to_vec();
    bytes[left..left + length].copy_from_slice(&right_record);
    bytes[right..right + length].copy_from_slice(&left_record);
}

fn duplicate_record(bytes: &mut [u8], source: usize, destination: usize, length: usize) {
    let source_record = bytes[source..source + length].to_vec();
    bytes[destination..destination + length].copy_from_slice(&source_record);
}

#[test]
fn codec_round_trips_canonical_abi() {
    let expected = fixture();
    let encoded = encode_ash_backend_abi(&expected).unwrap();
    assert_eq!(&encoded[0..4], b"ASHA");
    assert_eq!(&encoded[4..8], &VERSION.to_le_bytes());
    assert_eq!(&encoded[8..14], &[1, 0, 1, 0, 0, 0]);
    assert_eq!(&encoded[14..18], &[1, 0, 3, 0]);
    assert_eq!(&encoded[18..20], &[0, 0]);
    let decoded = decode_ash_backend_abi(&encoded).unwrap();
    assert_eq!(encode_ash_backend_abi(&decoded).unwrap(), encoded);
    assert_eq!(decoded, expected);
}

#[test]
fn codec_rejects_reflection_that_disagrees_with_the_shader_abi() {
    let valid = fixture();
    let encoded = encode_ash_backend_abi(&valid).unwrap();
    let reflection_offset = encoded.len() - postcard::to_stdvec(&valid.reflection).unwrap().len() - 4;
    let entry = valid.shader.entry_points[0].id;
    let mut cases = Vec::new();
    let mut missing_digest = valid.clone();
    missing_digest.reflection.payload_digest = [0; 32];
    cases.push((missing_digest, AshAbiError::ZeroReflectionPayloadDigest));
    let mut missing_entry = valid.clone();
    missing_entry.reflection.entries.clear();
    cases.push((
        missing_entry,
        AshAbiError::ReflectionEntryCountMismatch {
            reflection_entries: 0,
            shader_entries: 1,
        },
    ));
    let mut wrong_binding = valid.clone();
    wrong_binding.reflection.entries[0].bindings[0].key.binding = 9;
    cases.push((wrong_binding, AshAbiError::ReflectionBindingsMismatch { entry }));
    let mut wrong_size = valid;
    if let acacia_rhi::ShaderBindingType::Buffer {
        ref mut minimum_size, ..
    } = wrong_size.reflection.entries[0].bindings[0].ty
    {
        *minimum_size += 4;
    }
    cases.push((
        wrong_size,
        AshAbiError::ReflectionBufferRequirementMismatch {
            entry,
            key: crate::ShaderBindingKey {
                descriptor_set: 0,
                binding: 0,
            },
            reflected_minimum_size: Some(68),
            abi_minimum_size: Some(64),
        },
    ));
    for (invalid, expected) in cases {
        assert_eq!(encode_ash_backend_abi(&invalid).unwrap_err(), expected);
        let metadata = postcard::to_stdvec(&invalid.reflection).unwrap();
        let mut bytes = encoded[..reflection_offset].to_vec();
        bytes.extend_from_slice(&(metadata.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&metadata);
        assert_eq!(decode_ash_backend_abi(&bytes).unwrap_err(), expected);
    }
}

#[test]
fn codec_round_trips_absent_optionals_and_empty_collections() {
    let mut expected = fixture();
    let entry = &mut expected.shader.entry_points[0];
    entry.stage = ShaderStage::Vertex;
    let extension = &mut entry.extension;
    extension.workgroup_size = None;
    extension.workgroup_memory_size = 0;
    extension.push_constant_size = None;
    extension.bindings.clear();
    extension.sized_bindings.clear();
    extension.buffer_binding_requirements.clear();
    extension.baked_constants.clear();
    expected.reflection.entries[0].bindings.clear();

    let encoded = encode_ash_backend_abi(&expected).unwrap();
    assert_eq!(decode_ash_backend_abi(&encoded).unwrap(), expected);
}

#[test]
fn codec_rejects_a_target_without_a_version() {
    let mut no_api = fixture();
    no_api.target.api_version = [0, 1, 0];
    assert_eq!(
        encode_ash_backend_abi(&no_api).unwrap_err(),
        AshAbiError::ZeroTargetApiVersion { api_version: [0, 1, 0] }
    );

    let mut no_spirv = fixture();
    no_spirv.target.spirv_version = [0, 3];
    assert_eq!(
        encode_ash_backend_abi(&no_spirv).unwrap_err(),
        AshAbiError::ZeroTargetSpirvVersion { spirv_version: [0, 3] }
    );

    let mut encoded = encode_ash_backend_abi(&fixture()).unwrap();
    encoded[8..10].copy_from_slice(&0u16.to_le_bytes());
    assert_eq!(
        decode_ash_backend_abi(&encoded).unwrap_err(),
        AshAbiError::ZeroTargetApiVersion { api_version: [0, 1, 0] }
    );
}

#[test]
fn decoder_rejects_wrong_magic() {
    let mut encoded = encode_ash_backend_abi(&fixture()).unwrap();
    encoded[0] = b'V';
    assert_eq!(
        decode_ash_backend_abi(&encoded).unwrap_err(),
        AshAbiError::InvalidMagic {
            actual: *b"VSHA",
            expected: *MAGIC,
        }
    );
}

#[test]
fn decoder_rejects_unsupported_version() {
    let mut encoded = encode_ash_backend_abi(&fixture()).unwrap();
    let unsupported = VERSION + 1;
    encoded[4..8].copy_from_slice(&unsupported.to_le_bytes());
    assert_eq!(
        decode_ash_backend_abi(&encoded).unwrap_err(),
        AshAbiError::UnsupportedVersion {
            actual: unsupported,
            expected: VERSION,
        }
    );
}

#[test]
fn decoder_rejects_nonzero_header_reserved_field() {
    let mut encoded = encode_ash_backend_abi(&fixture()).unwrap();
    encoded[HEADER_RESERVED_OFFSET] = 1;
    assert_eq!(
        decode_ash_backend_abi(&encoded).unwrap_err(),
        AshAbiError::NonZeroReservedField {
            field: "header reserved field",
        }
    );
}

#[test]
fn decoder_rejects_trailing_bytes() {
    let mut encoded = encode_ash_backend_abi(&fixture()).unwrap();
    encoded.push(0);
    assert_eq!(
        decode_ash_backend_abi(&encoded).unwrap_err(),
        AshAbiError::TrailingBytes { remaining: 1 }
    );
}

#[test]
fn decoder_rejects_zero_entry_point_id() {
    let encoded = encode_ash_backend_abi(&fixture()).unwrap();
    let mut zero_namespace = encoded.clone();
    zero_namespace[FIRST_ENTRY_OFFSET..FIRST_ENTRY_OFFSET + 8].fill(0);
    assert_eq!(
        decode_ash_backend_abi(&zero_namespace).unwrap_err(),
        AshAbiError::ZeroEntryPointId { namespace: 0, local: 2 }
    );

    let mut zero_local = encoded;
    zero_local[FIRST_ENTRY_OFFSET + 8..FIRST_ENTRY_OFFSET + 16].fill(0);
    assert_eq!(
        decode_ash_backend_abi(&zero_local).unwrap_err(),
        AshAbiError::ZeroEntryPointId { namespace: 1, local: 0 }
    );
}

#[test]
fn decoder_rejects_noncanonical_collection_ordering_and_duplicates() {
    let encoded = encode_ash_backend_abi(&fixture()).unwrap();
    for (offset, size) in [
        (FIRST_BINDING_OFFSET, BINDING_SIZE),
        (FIRST_SIZED_BINDING_OFFSET, SIZED_BINDING_SIZE),
        (FIRST_BUFFER_BINDING_REQUIREMENT_OFFSET, BUFFER_BINDING_REQUIREMENT_SIZE),
        (FIRST_BAKED_CONSTANT_OFFSET, BAKED_CONSTANT_SIZE),
    ] {
        let mut reversed = encoded.clone();
        swap_records(&mut reversed, offset, offset + size, size);
        assert_decoder_rejects(&reversed);

        let mut duplicate = encoded.clone();
        duplicate_record(&mut duplicate, offset, offset + size, size);
        assert_decoder_rejects(&duplicate);
    }
}

#[test]
fn decoder_rejects_unknown_stage_and_nonzero_entry_reserved_fields() {
    let encoded = encode_ash_backend_abi(&fixture()).unwrap();
    let mut unknown_stage = encoded.clone();
    unknown_stage[ENTRY_STAGE_OFFSET] = 9;
    assert_decoder_rejects(&unknown_stage);

    let mut flags = encoded.clone();
    flags[ENTRY_FLAGS_OFFSET] = 1;
    assert_decoder_rejects(&flags);

    let mut reserved = encoded;
    reserved[ENTRY_RESERVED_OFFSET] = 1;
    assert_decoder_rejects(&reserved);
}

#[test]
fn decoder_rejects_malformed_baked_constants() {
    let encoded = encode_ash_backend_abi(&fixture()).unwrap();
    let mut unknown_tag = encoded.clone();
    unknown_tag[FIRST_BAKED_CONSTANT_OFFSET + 4] = 9;
    assert_decoder_rejects(&unknown_tag);

    let mut reserved = encoded.clone();
    reserved[FIRST_BAKED_CONSTANT_OFFSET + 5] = 1;
    assert_decoder_rejects(&reserved);

    let mut noncanonical_bool = encoded.clone();
    noncanonical_bool[FIRST_BAKED_CONSTANT_OFFSET + 8..FIRST_BAKED_CONSTANT_OFFSET + 12]
        .copy_from_slice(&2u32.to_le_bytes());
    assert_decoder_rejects(&noncanonical_bool);

    let mut oversized_f16 = encoded.clone();
    oversized_f16[FIRST_BAKED_CONSTANT_OFFSET + 4] = 4;
    oversized_f16[FIRST_BAKED_CONSTANT_OFFSET + 8..FIRST_BAKED_CONSTANT_OFFSET + 12]
        .copy_from_slice(&0x1_0000u32.to_le_bytes());
    assert_decoder_rejects(&oversized_f16);

    let mut nonfinite_f32 = encoded;
    nonfinite_f32[FIRST_BAKED_CONSTANT_OFFSET + 4] = 5;
    nonfinite_f32[FIRST_BAKED_CONSTANT_OFFSET + 8..FIRST_BAKED_CONSTANT_OFFSET + 12]
        .copy_from_slice(&f32::INFINITY.to_bits().to_le_bytes());
    assert_decoder_rejects(&nonfinite_f32);
}

#[test]
fn decoder_bounds_corrupt_counts_and_lengths() {
    let encoded = encode_ash_backend_abi(&fixture()).unwrap();
    let mut entry_count = encoded.clone();
    entry_count[ENTRY_COUNT_OFFSET..ENTRY_COUNT_OFFSET + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_decoder_rejects(&entry_count);

    let mut binding_count = encoded.clone();
    binding_count[BINDING_COUNT_OFFSET..BINDING_COUNT_OFFSET + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_decoder_rejects(&binding_count);

    let mut symbol_length = encoded;
    symbol_length[EMITTED_SYMBOL_LENGTH_OFFSET..EMITTED_SYMBOL_LENGTH_OFFSET + 2]
        .copy_from_slice(&u16::MAX.to_le_bytes());
    assert_decoder_rejects(&symbol_length);
}

#[test]
fn encoder_rejects_noncanonical_entry_point_ids() {
    let mut reversed = two_entry_fixture();
    reversed.shader.entry_points.reverse();
    assert_encoder_rejects(&reversed);

    let mut duplicate = two_entry_fixture();
    let first_id = duplicate.shader.entry_points[0].id;
    duplicate.shader.entry_points[1].id = first_id;
    assert_encoder_rejects(&duplicate);
}

#[test]
fn encoder_rejects_noncanonical_binding_maps() {
    let mut reversed = fixture();
    reversed.shader.entry_points[0].extension.bindings.reverse();
    assert_encoder_rejects(&reversed);

    let mut duplicate = fixture();
    duplicate.shader.entry_points[0].extension.bindings[1].group = 0;
    duplicate.shader.entry_points[0].extension.bindings[1].binding = 0;
    assert_encoder_rejects(&duplicate);

    let mut descriptor_collision = fixture();
    descriptor_collision.shader.entry_points[0].extension.bindings[1].descriptor_set = 0;
    descriptor_collision.shader.entry_points[0].extension.bindings[1].descriptor_binding = 0;
    assert_encoder_rejects(&descriptor_collision);
}

#[test]
fn encoder_rejects_noncanonical_sized_bindings() {
    let mut reversed = fixture();
    reversed.shader.entry_points[0].extension.sized_bindings.reverse();
    assert_encoder_rejects(&reversed);

    let mut duplicate = fixture();
    let first = duplicate.shader.entry_points[0].extension.sized_bindings[0];
    duplicate.shader.entry_points[0].extension.sized_bindings[1] = first;
    assert_encoder_rejects(&duplicate);

    let mut missing_requirement = fixture();
    missing_requirement.shader.entry_points[0].extension.sized_bindings[1] =
        VulkanSizedBinding { group: 2, binding: 0 };
    assert_encoder_rejects(&missing_requirement);
}

#[test]
fn encoder_rejects_noncanonical_buffer_binding_requirements() {
    let mut reversed = fixture();
    reversed.shader.entry_points[0]
        .extension
        .buffer_binding_requirements
        .reverse();
    assert_encoder_rejects(&reversed);

    let mut duplicate = fixture();
    let first = duplicate.shader.entry_points[0].extension.buffer_binding_requirements[0];
    duplicate.shader.entry_points[0].extension.buffer_binding_requirements[1] = first;
    assert_encoder_rejects(&duplicate);

    let mut zero_size = fixture();
    zero_size.shader.entry_points[0].extension.buffer_binding_requirements[0].minimum_size = 0;
    assert_encoder_rejects(&zero_size);

    let mut unmapped = fixture();
    unmapped.shader.entry_points[0].extension.sized_bindings[1] = VulkanSizedBinding { group: 2, binding: 0 };
    unmapped.shader.entry_points[0].extension.buffer_binding_requirements[1].group = 2;
    unmapped.shader.entry_points[0].extension.buffer_binding_requirements[1].binding = 0;
    assert_encoder_rejects(&unmapped);
}

#[test]
fn encoder_rejects_noncanonical_baked_constants() {
    let mut reversed = fixture();
    reversed.shader.entry_points[0].extension.baked_constants.reverse();
    assert_encoder_rejects(&reversed);

    let mut duplicate = fixture();
    duplicate.shader.entry_points[0].extension.baked_constants[1].id = 11;
    assert_encoder_rejects(&duplicate);

    let mut nonfinite_f16 = fixture();
    nonfinite_f16.shader.entry_points[0].extension.baked_constants[1].value = PipelineConstantValue::F16(0x7c00);
    assert_encoder_rejects(&nonfinite_f16);

    let mut nonfinite_f32 = fixture();
    nonfinite_f32.shader.entry_points[0].extension.baked_constants[1].value = PipelineConstantValue::F32(f32::NAN);
    assert_encoder_rejects(&nonfinite_f32);
}

#[test]
fn encoder_rejects_invalid_stage_metadata() {
    let mut missing_workgroup = fixture();
    missing_workgroup.shader.entry_points[0].extension.workgroup_size = None;
    assert_encoder_rejects(&missing_workgroup);

    let mut zero_dimension = fixture();
    zero_dimension.shader.entry_points[0].extension.workgroup_size = Some([8, 0, 1]);
    assert_encoder_rejects(&zero_dimension);

    let mut render_workgroup = fixture();
    render_workgroup.shader.entry_points[0].stage = ShaderStage::Fragment;
    assert_encoder_rejects(&render_workgroup);

    let mut render_memory = fixture();
    let render_entry = &mut render_memory.shader.entry_points[0];
    render_entry.stage = ShaderStage::Vertex;
    render_entry.extension.workgroup_size = None;
    assert_encoder_rejects(&render_memory);
}

#[test]
fn encoder_rejects_noncanonical_push_constant_sizes() {
    let mut zero = fixture();
    zero.shader.entry_points[0].extension.push_constant_size = Some(0);
    assert_encoder_rejects(&zero);

    let mut misaligned = fixture();
    misaligned.shader.entry_points[0].extension.push_constant_size = Some(2);
    assert_encoder_rejects(&misaligned);
}

#[test]
fn decoder_rejects_corrupt_reflection_preserving_postcard_source() {
    use std::error::Error;

    let valid = fixture();
    let encoded = encode_ash_backend_abi(&valid).unwrap();
    let reflection_offset = encoded.len() - postcard::to_stdvec(&valid.reflection).unwrap().len() - 4;
    let mut bytes = encoded[..reflection_offset].to_vec();
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.push(0xff);
    let error = decode_ash_backend_abi(&bytes).unwrap_err();
    assert!(matches!(error, AshAbiError::ReflectionDecode(_)));
    assert!(
        error
            .source()
            .and_then(|source| source.downcast_ref::<postcard::Error>())
            .is_some()
    );
}

#[test]
fn encoder_rejects_invalid_emitted_symbols() {
    use std::error::Error;

    let mut empty = fixture();
    empty.shader.entry_points[0].emitted_symbol.clear();
    let err = encode_ash_backend_abi(&empty).unwrap_err();
    assert_eq!(
        err,
        AshAbiError::InvalidShaderAbi(acacia_rhi::ShaderAbiValidationError::EmptyEmittedSymbol {
            id: ShaderEntryPointId::new(1, 2).unwrap(),
        })
    );
    assert!(
        err.source()
            .and_then(|source| source.downcast_ref::<acacia_rhi::ShaderAbiValidationError>())
            .is_some()
    );

    let mut nul = fixture();
    nul.shader.entry_points[0].emitted_symbol = "contains\0nul".to_string();
    assert_eq!(
        encode_ash_backend_abi(&nul).unwrap_err(),
        AshAbiError::InvalidShaderAbi(acacia_rhi::ShaderAbiValidationError::EmittedSymbolContainsNul {
            id: ShaderEntryPointId::new(1, 2).unwrap(),
        })
    );

    let mut duplicate = two_entry_fixture();
    duplicate.shader.entry_points[1].emitted_symbol = "main".to_string();
    assert_eq!(
        encode_ash_backend_abi(&duplicate).unwrap_err(),
        AshAbiError::InvalidShaderAbi(acacia_rhi::ShaderAbiValidationError::DuplicateEmittedSymbol {
            symbol: "main".to_string(),
        })
    );

    let mut too_long = fixture();
    too_long.shader.entry_points[0].emitted_symbol = "x".repeat(usize::from(u16::MAX) + 1);
    let err = encode_ash_backend_abi(&too_long).unwrap_err();
    assert!(matches!(
        err,
        AshAbiError::FieldExceedsU16 {
            field: "emitted entry point name",
            ..
        }
    ));
    assert!(
        err.source()
            .and_then(|source| source.downcast_ref::<std::num::TryFromIntError>())
            .is_some()
    );
}

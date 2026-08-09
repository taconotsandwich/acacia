use super::*;

fn fixture() -> MetalBackendAbi {
    MetalBackendAbi {
        target: MetalTarget {
            platform: MetalTargetPlatform::MacOs,
            environment: MetalTargetEnvironment::Native,
            minimum_os_version: [14, 0, 0],
        },
        interface_digest: [7; 32],
        entry_points: vec![MetalEntryPointAbi {
            id: ShaderEntryPointId::new(1, 2).unwrap(),
            entry_point: "main".to_string(),
            function_name: "main_0123".to_string(),
            stage: ShaderStage::Compute,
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
            sized_bindings: vec![MetalSizedBinding {
                group: 0,
                binding: 0,
            }],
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
        }],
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
fn codec_round_trips_final_entry_with_only_a_binding_collection() {
    let mut expected = fixture();
    let entry = &mut expected.entry_points[0];
    entry.stage = ShaderStage::Vertex;
    entry.workgroup_size = None;
    entry.workgroup_memory_size = 0;
    entry.threadgroup_memory_lengths.clear();
    entry.immediate_data_size = None;
    entry.sizes_buffer_slot = None;
    entry.immediates_buffer_slot = None;
    entry.bindings[0].buffer = None;
    entry.bindings[0].texture = Some(0);
    entry.sized_bindings.clear();
    entry.buffer_binding_requirements.clear();
    entry.function_constant_ids.clear();
    entry.baked_constants.clear();

    let encoded = encode_metal_backend_abi(&expected).unwrap();
    assert_eq!(decode_metal_backend_abi(&encoded).unwrap(), expected);
}

#[test]
fn decoder_rejects_trailing_bytes() {
    let mut encoded = encode_metal_backend_abi(&fixture()).unwrap();
    encoded.push(0);
    assert!(decode_metal_backend_abi(&encoded).is_err());
}

#[test]
fn encoder_rejects_noncanonical_maps_and_baked_constants() {
    let mut abi = fixture();
    abi.entry_points[0].bindings.push(MetalBindingMap {
        group: 0,
        binding: 0,
        buffer: None,
        texture: Some(0),
        sampler: None,
    });
    assert!(encode_metal_backend_abi(&abi).is_err());

    let mut abi = fixture();
    abi.entry_points[0].function_constant_ids.push(11);
    assert!(encode_metal_backend_abi(&abi).is_err());

    let mut abi = fixture();
    abi.entry_points[0].baked_constants[0].value = PipelineConstantValue::F32(f32::NAN);
    assert!(encode_metal_backend_abi(&abi).is_err());
}

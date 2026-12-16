use acacia_rhi::{GraphicsFeatures, ObjectHandle, RhiDevice};

use super::*;
use crate::vulkan::live_device::live_adapter;

fn assert_ash_shader_error<T>(result: RhiResult<T>, check: impl FnOnce(&AshShaderError) -> bool) {
    match result {
        Err(RhiError::ShaderRejected(source)) => {
            let error = source
                .downcast_ref::<AshShaderError>()
                .expect("ShaderRejected source must be AshShaderError");
            assert!(check(error), "unexpected AshShaderError: {error:?}");
        }
        Err(other) => panic!("expected ShaderRejected, got {other:?}"),
        Ok(_) => panic!("expected ShaderRejected, got Ok"),
    }
}

#[test]
fn shader_preparation_holds_payload_target_and_identity_together() {
    let descriptor = test_compute_shader_descriptor();
    let environment = ShaderEnvironment::new(
        GraphicsFeatures::IMMEDIATE_DATA,
        &vk::PhysicalDeviceFeatures::default(),
        &vk::PhysicalDevice16BitStorageFeatures::default(),
        &vk::PhysicalDeviceMultiviewFeatures::default(),
        None,
    );
    let (entries, words) = prepare_shader(&descriptor, vk::API_VERSION_1_2, &environment).unwrap();
    assert_eq!(entries[0].abi.emitted_symbol, "main");
    assert_eq!(words[0], SPIRV_MAGIC);

    let mut changed_payload = descriptor.clone();
    Arc::make_mut(&mut changed_payload.artifact.payload)[8] ^= 1;
    assert_ash_shader_error(
        prepare_shader(&changed_payload, vk::API_VERSION_1_2, &environment),
        |error| matches!(error, AshShaderError::ReflectionPayloadDigestMismatch),
    );

    let mut required_feature = descriptor.clone();
    let mut abi = decode_ash_backend_abi(&required_feature.artifact.backend_abi).unwrap();
    abi.reflection.required_features |= GraphicsFeatures::SHADER_F16;
    required_feature.artifact.backend_abi = crate::encode_ash_backend_abi(&abi).unwrap().into();
    assert_ash_shader_error(
        prepare_shader(&required_feature, vk::API_VERSION_1_2, &environment),
        |error| {
            matches!(
                error,
                AshShaderError::MissingRequiredDeviceFeatures {
                    missing_features,
                    missing_sample_rate_shading: false,
                } if *missing_features == GraphicsFeatures::SHADER_F16
            )
        },
    );

    let mut wrong_backend = descriptor.clone();
    wrong_backend.artifact.backend = BackendId::WGPU;
    assert_ash_shader_error(
        prepare_shader(&wrong_backend, vk::API_VERSION_1_2, &environment),
        |error| matches!(error, AshShaderError::WrongBackend { actual } if *actual == BackendId::WGPU),
    );

    let mut wrong_interface = descriptor.clone();
    wrong_interface.interface_digest = [4; 32];
    assert_ash_shader_error(
        prepare_shader(&wrong_interface, vk::API_VERSION_1_2, &environment),
        |error| matches!(error, AshShaderError::InterfaceDigestMismatch),
    );

    assert_ash_shader_error(
        prepare_shader(&descriptor, vk::API_VERSION_1_0, &environment),
        |error| matches!(error, AshShaderError::UnsupportedTargetApiVersion { .. }),
    );

    let mut wrong_payload_version = descriptor.clone();
    Arc::make_mut(&mut wrong_payload_version.artifact.payload)[5] = 4;
    assert_ash_shader_error(
        prepare_shader(&wrong_payload_version, vk::API_VERSION_1_2, &environment),
        |error| {
            matches!(
                error,
                AshShaderError::SpirvPayloadVersionMismatch {
                    payload_version: [1, 4],
                    ..
                }
            )
        },
    );

    let mut bad_abi = descriptor;
    bad_abi.artifact.backend_abi = vec![0u8; 4].into();
    let error = prepare_shader(&bad_abi, vk::API_VERSION_1_2, &environment).unwrap_err();
    let shader_error = std::error::Error::source(&error)
        .and_then(|source| source.downcast_ref::<AshShaderError>())
        .expect("RhiError::ShaderRejected must expose AshShaderError as source");
    assert!(matches!(shader_error, AshShaderError::InvalidAbi(_)));
    assert!(
        std::error::Error::source(shader_error)
            .and_then(|source| source.downcast_ref::<crate::AshAbiError>())
            .is_some()
    );
}

#[test]
fn spirv_capability_declarations_follow_the_enabled_device() {
    let basic = ShaderEnvironment::new(
        GraphicsFeatures::empty(),
        &vk::PhysicalDeviceFeatures::default(),
        &vk::PhysicalDevice16BitStorageFeatures::default(),
        &vk::PhysicalDeviceMultiviewFeatures::default(),
        None,
    );
    let storage_images = ShaderEnvironment::new(
        GraphicsFeatures::empty(),
        &vk::PhysicalDeviceFeatures::default().shader_storage_image_extended_formats(true),
        &vk::PhysicalDevice16BitStorageFeatures::default(),
        &vk::PhysicalDeviceMultiviewFeatures::default(),
        None,
    );
    let mut words = vec![SPIRV_MAGIC, 0x0001_0300, 0, 1, 0];
    words.extend([0x0002_0011, spirv::Capability::StorageImageExtendedFormats as u32]);

    assert_ash_shader_error(validate_spirv_declarations(&words, &basic), |error| {
        matches!(
            error,
            AshShaderError::DisabledSpirvCapability {
                capability: spirv::Capability::StorageImageExtendedFormats
            }
        )
    });
    assert!(validate_spirv_declarations(&words, &storage_images).is_ok());

    words[SPIRV_HEADER_WORDS] = spirv::Op::Capability as u32;
    assert_ash_shader_error(validate_spirv_declarations(&words, &storage_images), |error| {
        matches!(error, AshShaderError::TruncatedSpirvInstructionStream)
    });

    let non_uniform = ShaderEnvironment::new(
        GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX,
        &vk::PhysicalDeviceFeatures::default(),
        &vk::PhysicalDevice16BitStorageFeatures::default(),
        &vk::PhysicalDeviceMultiviewFeatures::default(),
        None,
    );
    let non_uniform_words = vec![
        SPIRV_MAGIC,
        0x0001_0300,
        0,
        1,
        0,
        0x0002_0011,
        spirv::Capability::ShaderNonUniform as u32,
    ];
    assert!(validate_spirv_declarations(&non_uniform_words, &non_uniform).is_ok());
    assert_ash_shader_error(validate_spirv_declarations(&non_uniform_words, &basic), |error| {
        matches!(
            error,
            AshShaderError::DisabledSpirvCapability {
                capability: spirv::Capability::ShaderNonUniform
            }
        )
    });
    let sampled_non_uniform_words = vec![
        SPIRV_MAGIC,
        0x0001_0300,
        0,
        1,
        0,
        0x0002_0011,
        spirv::Capability::SampledImageArrayNonUniformIndexing as u32,
    ];
    assert!(validate_spirv_declarations(&sampled_non_uniform_words, &non_uniform).is_ok());
    assert_ash_shader_error(
        validate_spirv_declarations(&sampled_non_uniform_words, &basic),
        |error| {
            matches!(
                error,
                AshShaderError::DisabledSpirvCapability {
                    capability: spirv::Capability::SampledImageArrayNonUniformIndexing
                }
            )
        },
    );

    let runtime_arrays = ShaderEnvironment::new(
        GraphicsFeatures::TEXTURE_BINDING_ARRAY,
        &vk::PhysicalDeviceFeatures::default().shader_sampled_image_array_dynamic_indexing(true),
        &vk::PhysicalDevice16BitStorageFeatures::default(),
        &vk::PhysicalDeviceMultiviewFeatures::default(),
        Some(&vk::PhysicalDeviceVulkan12Features::default().runtime_descriptor_array(true)),
    );
    let runtime_array_words = vec![
        SPIRV_MAGIC,
        0x0001_0300,
        0,
        1,
        0,
        0x0002_0011,
        spirv::Capability::RuntimeDescriptorArray as u32,
    ];
    assert!(validate_spirv_declarations(&runtime_array_words, &runtime_arrays).is_ok());
    assert_ash_shader_error(validate_spirv_declarations(&runtime_array_words, &basic), |error| {
        matches!(
            error,
            AshShaderError::DisabledSpirvCapability {
                capability: spirv::Capability::RuntimeDescriptorArray
            }
        )
    });
}

#[test]
fn live_validated_spirv_creates_a_shader_module() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let shader = device.create_shader(&test_compute_shader_descriptor()).unwrap();

    device.destroy(ObjectHandle::Shader(shader)).unwrap();
}

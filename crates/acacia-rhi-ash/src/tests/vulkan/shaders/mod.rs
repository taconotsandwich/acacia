use acacia_rhi::{GraphicsFeatures, ObjectHandle, RhiDevice};

use super::super::instance::VulkanInstance;
use super::*;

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

    let mut wrong_backend = descriptor.clone();
    wrong_backend.artifact.backend = BackendId::WGPU;
    assert!(matches!(
        prepare_shader(&wrong_backend, vk::API_VERSION_1_2, &environment),
        Err(RhiError::ShaderRejected { .. })
    ));

    let mut wrong_interface = descriptor.clone();
    wrong_interface.interface_digest = [4; 32];
    assert!(matches!(
        prepare_shader(&wrong_interface, vk::API_VERSION_1_2, &environment),
        Err(RhiError::ShaderRejected { .. })
    ));

    assert!(matches!(
        prepare_shader(&descriptor, vk::API_VERSION_1_0, &environment),
        Err(RhiError::ShaderRejected { .. })
    ));

    let mut wrong_payload_version = descriptor;
    Arc::make_mut(&mut wrong_payload_version.artifact.payload)[5] = 4;
    assert!(matches!(
        prepare_shader(&wrong_payload_version, vk::API_VERSION_1_2, &environment,),
        Err(RhiError::ShaderRejected { .. })
    ));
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
    words.extend([
        0x0002_0011,
        spirv::Capability::StorageImageExtendedFormats as u32,
    ]);

    assert!(matches!(
        validate_spirv_declarations(&words, &basic),
        Err(RhiError::ShaderRejected { .. })
    ));
    assert!(validate_spirv_declarations(&words, &storage_images).is_ok());

    words[SPIRV_HEADER_WORDS] = spirv::Op::Capability as u32;
    assert!(matches!(
        validate_spirv_declarations(&words, &storage_images),
        Err(RhiError::ShaderRejected { .. })
    ));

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
    assert!(matches!(
        validate_spirv_declarations(&non_uniform_words, &basic),
        Err(RhiError::ShaderRejected { .. })
    ));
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
    assert!(matches!(
        validate_spirv_declarations(&sampled_non_uniform_words, &basic),
        Err(RhiError::ShaderRejected { .. })
    ));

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
    assert!(matches!(
        validate_spirv_declarations(&runtime_array_words, &basic),
        Err(RhiError::ShaderRejected { .. })
    ));
}

// The default suite runs on machines without a Vulkan loader or physical device.
#[test]
#[ignore]
fn live_validated_spirv_creates_a_shader_module() {
    let instance = Arc::new(VulkanInstance::new().expect("a Vulkan loader is available"));
    let Some((physical_device, adapter)) = instance
        .advertised_adapter(0)
        .expect("the Vulkan adapter query succeeds")
    else {
        return;
    };
    let device = VulkanDevice::new(
        Arc::clone(&instance),
        physical_device,
        adapter,
        GraphicsFeatures::empty(),
    )
    .expect("the Vulkan logical device is created");
    let shader = device
        .create_shader(&test_compute_shader_descriptor())
        .unwrap();

    device.destroy(ObjectHandle::Shader(shader)).unwrap();
}

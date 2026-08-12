use std::{io::Cursor, sync::Arc};

use acacia_rhi::{
    ArtifactFormatId, BackendId, GraphicsFeatures, RhiError, RhiResult, ShaderDescriptor,
    ShaderHandle,
};
use ash::vk;

use crate::{decode_ash_backend_abi, AshBackendAbi};

use super::{
    device::{lock, DeviceOwner, VulkanDevice},
    error::shader_error,
    shader_reflection::{validate_spirv_module, NativeShaderEntry},
};

const SPIRV_MAGIC: u32 = 0x0723_0203;
const SPIRV_HEADER_WORDS: usize = 5;

pub(super) struct NativeShader {
    pub value: vk::ShaderModule,
    pub _entry_points: Arc<[NativeShaderEntry]>,
    owner: Arc<DeviceOwner>,
}

pub(super) struct ShaderEnvironment {
    validator: naga::valid::Capabilities,
    declarations: Vec<spirv::Capability>,
}

impl ShaderEnvironment {
    pub(super) fn new(
        selected: GraphicsFeatures,
        core: &vk::PhysicalDeviceFeatures,
        storage16: &vk::PhysicalDevice16BitStorageFeatures<'_>,
        multiview: &vk::PhysicalDeviceMultiviewFeatures<'_>,
        vulkan12: Option<&vk::PhysicalDeviceVulkan12Features<'_>>,
    ) -> Self {
        use naga::valid::Capabilities as N;
        use spirv::Capability as S;

        let mut validator = N::EARLY_DEPTH_TEST
            | N::SHADER_FLOAT16_IN_FLOAT32
            | N::TEXTURE_ATOMIC
            | N::MEMORY_DECORATION_COHERENT
            | N::MEMORY_DECORATION_VOLATILE;
        let mut declarations = vec![
            S::Shader,
            S::Matrix,
            S::DerivativeControl,
            S::ImageQuery,
            S::Sampled1D,
            S::Image1D,
        ];
        let enabled = |value| value != vk::FALSE;
        if selected.contains(GraphicsFeatures::IMMEDIATE_DATA) {
            validator |= N::IMMEDIATES;
        }
        if selected.contains(GraphicsFeatures::TEXTURE_BINDING_ARRAY) {
            validator |= N::TEXTURE_AND_SAMPLER_BINDING_ARRAY;
        }
        if selected.contains(GraphicsFeatures::BUFFER_BINDING_ARRAY) {
            validator |= N::BUFFER_BINDING_ARRAY;
        }
        if selected.contains(GraphicsFeatures::STORAGE_RESOURCE_BINDING_ARRAY) {
            validator |= N::STORAGE_BUFFER_BINDING_ARRAY | N::STORAGE_TEXTURE_BINDING_ARRAY;
        }
        if selected.contains(GraphicsFeatures::TEXTURE_FORMAT_16BIT_NORM) {
            validator |= N::STORAGE_TEXTURE_16BIT_NORM_FORMATS;
        }
        if selected.contains(GraphicsFeatures::CUBE_ARRAY_TEXTURES) {
            validator |= N::CUBE_ARRAY_TEXTURES;
            declarations.extend([S::SampledCubeArray, S::ImageCubeArray]);
        }
        if selected.contains(GraphicsFeatures::DUAL_SOURCE_BLENDING) {
            validator |= N::DUAL_SOURCE_BLENDING;
        }
        if selected.contains(GraphicsFeatures::MULTIVIEW) && enabled(multiview.multiview) {
            validator |= N::MULTIVIEW;
            declarations.push(S::MultiView);
        }
        if selected.contains(GraphicsFeatures::SHADER_F16)
            && vulkan12.is_some_and(|features| enabled(features.shader_float16))
        {
            validator |= N::SHADER_FLOAT16;
            declarations.push(S::Float16);
            if enabled(storage16.storage_buffer16_bit_access) {
                declarations.push(S::StorageBuffer16BitAccess);
            }
            if enabled(storage16.uniform_and_storage_buffer16_bit_access) {
                declarations.push(S::UniformAndStorageBuffer16BitAccess);
            }
        }
        if selected.contains(GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX) {
            validator |= N::TEXTURE_AND_SAMPLER_BINDING_ARRAY_NON_UNIFORM_INDEXING
                | N::STORAGE_BUFFER_BINDING_ARRAY_NON_UNIFORM_INDEXING;
            declarations.extend([
                S::ShaderNonUniform,
                S::SampledImageArrayNonUniformIndexing,
                S::StorageBufferArrayNonUniformIndexing,
            ]);
        }
        if selected.contains(GraphicsFeatures::UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX) {
            validator |= N::BUFFER_BINDING_ARRAY_NON_UNIFORM_INDEXING
                | N::STORAGE_TEXTURE_BINDING_ARRAY_NON_UNIFORM_INDEXING;
            declarations.extend([
                S::ShaderNonUniform,
                S::UniformBufferArrayNonUniformIndexing,
                S::StorageImageArrayNonUniformIndexing,
            ]);
        }
        if enabled(core.shader_sampled_image_array_dynamic_indexing) {
            declarations.push(S::SampledImageArrayDynamicIndexing);
        }
        if enabled(core.shader_uniform_buffer_array_dynamic_indexing) {
            declarations.push(S::UniformBufferArrayDynamicIndexing);
        }
        if enabled(core.shader_storage_buffer_array_dynamic_indexing) {
            declarations.push(S::StorageBufferArrayDynamicIndexing);
        }
        if enabled(core.shader_storage_image_array_dynamic_indexing) {
            declarations.push(S::StorageImageArrayDynamicIndexing);
        }
        if vulkan12.is_some_and(|features| enabled(features.runtime_descriptor_array)) {
            declarations.push(S::RuntimeDescriptorArray);
        }
        if enabled(core.sample_rate_shading) {
            validator |= N::MULTISAMPLED_SHADING;
            declarations.push(S::SampleRateShading);
        }
        if enabled(core.shader_storage_image_extended_formats) {
            declarations.push(S::StorageImageExtendedFormats);
        }
        declarations.sort_unstable();
        declarations.dedup();
        Self {
            validator,
            declarations,
        }
    }

    fn allows(&self, capability: spirv::Capability) -> bool {
        self.declarations.binary_search(&capability).is_ok()
    }
}

impl Drop for NativeShader {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns the shader module and retains its logical device.
        unsafe { self.owner.raw().destroy_shader_module(self.value, None) };
    }
}

impl VulkanDevice {
    pub(super) fn create_shader_impl(
        &self,
        descriptor: &ShaderDescriptor,
    ) -> RhiResult<ShaderHandle> {
        let (entry_points, words) = prepare_shader(
            descriptor,
            self.owner.api_version(),
            &self.shader_environment,
        )?;
        let create_info = vk::ShaderModuleCreateInfo::default().code(&words);
        // SAFETY: read_spv produced aligned words from a complete little-endian payload, and the
        // retained owner keeps the logical device alive for the module's full lifetime.
        let value = unsafe { self.owner.raw().create_shader_module(&create_info, None) }
            .map_err(|error| shader_error("failed to create a Vulkan shader module", error))?;
        Ok(lock(&self.shaders).insert(NativeShader {
            value,
            _entry_points: Arc::from(entry_points),
            owner: Arc::clone(&self.owner),
        }))
    }
}

fn prepare_shader(
    descriptor: &ShaderDescriptor,
    device_api_version: u32,
    environment: &ShaderEnvironment,
) -> RhiResult<(Vec<NativeShaderEntry>, Vec<u32>)> {
    if descriptor.artifact.backend != BackendId::VULKAN {
        return Err(rejected(format!(
            "artifact targets backend {:?}, not Vulkan",
            descriptor.artifact.backend
        )));
    }
    if descriptor.artifact.format != ArtifactFormatId::SPIR_V {
        return Err(rejected(format!(
            "unsupported Vulkan artifact format {:?}",
            descriptor.artifact.format
        )));
    }
    if [
        descriptor.package_digest,
        descriptor.artifact_digest,
        descriptor.interface_digest,
    ]
    .iter()
    .any(|digest| digest.iter().all(|byte| *byte == 0))
    {
        return Err(rejected(
            "shader package, artifact, and interface digests must be nonzero",
        ));
    }
    let abi = decode_ash_backend_abi(&descriptor.artifact.backend_abi)
        .map_err(|error| rejected(format!("invalid Vulkan backend ABI: {error}")))?;
    if descriptor.interface_digest != abi.shader.interface_digest {
        return Err(rejected(
            "Vulkan ABI was built for a different shader interface digest",
        ));
    }
    validate_target(&abi, device_api_version)?;
    let payload = descriptor.artifact.payload.as_ref();
    if payload.len() < SPIRV_HEADER_WORDS * 4 || !payload.len().is_multiple_of(4) {
        return Err(rejected(
            "SPIR-V payload is not a complete word-aligned module",
        ));
    }
    if u32::from_le_bytes(payload[0..4].try_into().expect("four-byte slice")) != SPIRV_MAGIC {
        return Err(rejected("SPIR-V payload is not a little-endian module"));
    }
    let header_version = u32::from_le_bytes(payload[4..8].try_into().expect("four-byte slice"));
    let payload_version = [
        ((header_version >> 16) & 0xff) as u16,
        ((header_version >> 8) & 0xff) as u16,
    ];
    if payload_version != abi.target.spirv_version {
        return Err(rejected(format!(
            "SPIR-V payload version {}.{} differs from ABI target {}.{}",
            payload_version[0],
            payload_version[1],
            abi.target.spirv_version[0],
            abi.target.spirv_version[1]
        )));
    }
    let words = ash::util::read_spv(&mut Cursor::new(payload))
        .map_err(|error| rejected(format!("invalid SPIR-V payload: {error}")))?;
    validate_spirv_declarations(&words, environment)?;
    let entry_points = validate_spirv_module(&abi, payload, environment.validator)?;
    Ok((entry_points, words))
}

fn validate_spirv_declarations(words: &[u32], environment: &ShaderEnvironment) -> RhiResult<()> {
    let mut index = SPIRV_HEADER_WORDS;
    while index < words.len() {
        let instruction = words[index];
        let word_count = usize::from((instruction >> 16) as u16);
        if word_count == 0 || index.saturating_add(word_count) > words.len() {
            return Err(rejected("SPIR-V instruction stream is truncated"));
        }
        if instruction & 0xffff == spirv::Op::Capability as u32 {
            if word_count != 2 {
                return Err(rejected("SPIR-V capability instruction is malformed"));
            }
            let capability = spirv::Capability::from_u32(words[index + 1])
                .ok_or_else(|| rejected("SPIR-V declares an unknown capability"))?;
            if !environment.allows(capability) {
                return Err(rejected(format!(
                    "SPIR-V capability {capability:?} is not enabled on this device"
                )));
            }
        }
        index += word_count;
    }
    Ok(())
}

fn validate_target(abi: &AshBackendAbi, device_api_version: u32) -> RhiResult<()> {
    let [major, minor, patch] = abi.target.api_version;
    if major > 0x7f || minor > 0x03ff || patch > 0x0fff {
        return Err(rejected("Vulkan ABI target version is out of range"));
    }
    let target_api = vk::make_api_version(0, u32::from(major), u32::from(minor), u32::from(patch));
    if target_api < vk::API_VERSION_1_1 || target_api > device_api_version {
        return Err(rejected(format!(
            "Vulkan ABI targets {major}.{minor}.{patch}, outside the device API range"
        )));
    }
    let maximum_spirv = if target_api >= vk::API_VERSION_1_2 {
        [1, 5]
    } else {
        [1, 3]
    };
    if abi.target.spirv_version < [1, 0] || abi.target.spirv_version > maximum_spirv {
        return Err(rejected(format!(
            "SPIR-V {}.{} is unsupported by Vulkan {major}.{minor}",
            abi.target.spirv_version[0], abi.target.spirv_version[1]
        )));
    }
    Ok(())
}

fn rejected(reason: impl Into<String>) -> RhiError {
    RhiError::ShaderRejected {
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use acacia_rhi::{
        GraphicsFeatures, ObjectHandle, RhiDevice, ShaderAbi, ShaderAbiEntry, ShaderArtifact,
        ShaderEntryPointId, ShaderStage,
    };

    use crate::{encode_ash_backend_abi, VulkanEntryPointExtension, VulkanTarget};

    use super::super::instance::VulkanInstance;
    use super::*;

    fn descriptor() -> ShaderDescriptor {
        let abi = AshBackendAbi {
            target: VulkanTarget {
                api_version: [1, 1, 0],
                spirv_version: [1, 3],
            },
            shader: ShaderAbi {
                interface_digest: [3; 32],
                entry_points: vec![ShaderAbiEntry {
                    id: ShaderEntryPointId::new(1, 1).unwrap(),
                    stage: ShaderStage::Compute,
                    emitted_symbol: "main".to_string(),
                    extension: VulkanEntryPointExtension {
                        workgroup_size: Some([1, 1, 1]),
                        workgroup_memory_size: 0,
                        push_constant_size: None,
                        bindings: Vec::new(),
                        sized_bindings: Vec::new(),
                        buffer_binding_requirements: Vec::new(),
                        baked_constants: Vec::new(),
                    },
                }],
            },
        };
        let words = [
            SPIRV_MAGIC,
            0x0001_0300,
            0,
            5,
            0,
            0x0002_0011,
            1,
            0x0003_000e,
            0,
            1,
            0x0005_000f,
            5,
            3,
            0x6e69_616d,
            0,
            0x0006_0010,
            3,
            17,
            1,
            1,
            1,
            0x0002_0013,
            1,
            0x0003_0021,
            2,
            1,
            0x0005_0036,
            1,
            3,
            0,
            2,
            0x0002_00f8,
            4,
            0x0001_00fd,
            0x0001_0038,
        ];
        let payload = words
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        ShaderDescriptor {
            label: None,
            package_digest: [1; 32],
            artifact_digest: [2; 32],
            interface_digest: [3; 32],
            artifact: ShaderArtifact {
                backend: BackendId::VULKAN,
                format: ArtifactFormatId::SPIR_V,
                payload: payload.into(),
                backend_abi: encode_ash_backend_abi(&abi).unwrap().into(),
            },
        }
    }

    #[test]
    fn shader_preparation_holds_payload_target_and_identity_together() {
        let descriptor = descriptor();
        let environment = ShaderEnvironment::new(
            GraphicsFeatures::IMMEDIATE_DATA,
            &vk::PhysicalDeviceFeatures::default(),
            &vk::PhysicalDevice16BitStorageFeatures::default(),
            &vk::PhysicalDeviceMultiviewFeatures::default(),
            None,
        );
        let (entries, words) =
            prepare_shader(&descriptor, vk::API_VERSION_1_2, &environment).unwrap();
        assert_eq!(entries[0]._abi.emitted_symbol, "main");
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
            &vk::PhysicalDeviceFeatures::default()
                .shader_sampled_image_array_dynamic_indexing(true),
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
        let shader = device.create_shader(&descriptor()).unwrap();

        device.destroy(ObjectHandle::Shader(shader)).unwrap();
    }
}

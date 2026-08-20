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
    pub entry_points: Arc<[NativeShaderEntry]>,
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
            entry_points: Arc::from(entry_points),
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
#[path = "../tests/vulkan/shaders/test_fixtures/mod.rs"]
mod test_fixtures;

#[cfg(test)]
pub(super) use test_fixtures::{
    test_compute_shader_descriptor, test_render_shader_descriptor,
    test_storage_compute_shader_descriptor,
};

#[cfg(test)]
#[path = "../tests/vulkan/shaders/mod.rs"]
mod tests;

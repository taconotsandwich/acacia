use std::{io::Cursor, sync::Arc};

use acacia_rhi::{ArtifactFormatId, BackendId, GraphicsFeatures, RhiError, RhiResult, ShaderDescriptor, ShaderHandle};
use ash::vk;

use crate::{AshBackendAbi, AshShaderError, decode_ash_backend_abi};

use super::{
    device::{DeviceOwner, VulkanDevice, lock},
    error::shader_error,
    shader_reflection::NativeShaderEntry,
};

const SPIRV_MAGIC: u32 = 0x0723_0203;
const SPIRV_HEADER_WORDS: usize = 5;

pub(super) struct NativeShader {
    pub value: vk::ShaderModule,
    pub entry_points: Arc<[NativeShaderEntry]>,
    owner: Arc<DeviceOwner>,
}

pub(super) struct ShaderEnvironment {
    features: GraphicsFeatures,
    sample_rate_shading: bool,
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
        use spirv::Capability as S;

        let mut features = selected;
        let mut declarations = vec![
            S::Shader,
            S::Matrix,
            S::DerivativeControl,
            S::ImageQuery,
            S::Sampled1D,
            S::Image1D,
        ];
        let enabled = |value| value != vk::FALSE;
        if selected.contains(GraphicsFeatures::CUBE_ARRAY_TEXTURES) {
            declarations.extend([S::SampledCubeArray, S::ImageCubeArray]);
        }
        if selected.contains(GraphicsFeatures::MULTIVIEW) && enabled(multiview.multiview) {
            declarations.push(S::MultiView);
        }
        if selected.contains(GraphicsFeatures::SHADER_F16)
            && vulkan12.is_some_and(|features| enabled(features.shader_float16))
        {
            declarations.push(S::Float16);
            if enabled(storage16.storage_buffer16_bit_access) {
                declarations.push(S::StorageBuffer16BitAccess);
            }
            if enabled(storage16.uniform_and_storage_buffer16_bit_access) {
                declarations.push(S::UniformAndStorageBuffer16BitAccess);
            }
        }
        if selected.contains(GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX) {
            declarations.extend([
                S::ShaderNonUniform,
                S::SampledImageArrayNonUniformIndexing,
                S::StorageBufferArrayNonUniformIndexing,
            ]);
        }
        if selected.contains(GraphicsFeatures::UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX) {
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
            declarations.push(S::SampleRateShading);
        }
        if enabled(core.shader_storage_image_extended_formats) {
            declarations.push(S::StorageImageExtendedFormats);
        }
        if !enabled(multiview.multiview) {
            features.remove(GraphicsFeatures::MULTIVIEW);
        }
        if !vulkan12.is_some_and(|features| enabled(features.shader_float16)) {
            features.remove(GraphicsFeatures::SHADER_F16);
        }
        declarations.sort_unstable();
        declarations.dedup();
        Self {
            features,
            sample_rate_shading: enabled(core.sample_rate_shading),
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
    pub(super) fn create_shader_impl(&self, descriptor: &ShaderDescriptor) -> RhiResult<ShaderHandle> {
        let (entry_points, words) = prepare_shader(descriptor, self.owner.api_version(), &self.shader_environment)?;
        let create_info = vk::ShaderModuleCreateInfo::default().code(&words);
        // SAFETY: read_spv produced aligned words from a complete little-endian payload, and the
        // retained owner keeps the logical device alive for the module's full lifetime.
        let value = unsafe { self.owner.raw().create_shader_module(&create_info, None) }
            .map_err(|error| shader_error("failed to create a Vulkan shader module", error))?;
        Ok(lock(&self.shaders).insert(Arc::new(NativeShader {
            value,
            entry_points: Arc::from(entry_points),
            owner: Arc::clone(&self.owner),
        })))
    }
}

fn prepare_shader(
    descriptor: &ShaderDescriptor,
    device_api_version: u32,
    environment: &ShaderEnvironment,
) -> RhiResult<(Vec<NativeShaderEntry>, Vec<u32>)> {
    if descriptor.artifact.backend != BackendId::VULKAN {
        return Err(rejected(AshShaderError::WrongBackend {
            actual: descriptor.artifact.backend,
        }));
    }
    if descriptor.artifact.format != ArtifactFormatId::SPIR_V {
        return Err(rejected(AshShaderError::UnsupportedFormat {
            actual: descriptor.artifact.format,
        }));
    }
    for (kind, digest) in [
        ("package", descriptor.package_digest),
        ("artifact", descriptor.artifact_digest),
        ("interface", descriptor.interface_digest),
    ] {
        if digest.iter().all(|byte| *byte == 0) {
            return Err(rejected(AshShaderError::ZeroDigest { kind }));
        }
    }
    let abi = decode_ash_backend_abi(&descriptor.artifact.backend_abi)
        .map_err(|error| rejected(AshShaderError::InvalidAbi(error)))?;
    if descriptor.interface_digest != abi.shader.interface_digest {
        return Err(rejected(AshShaderError::InterfaceDigestMismatch));
    }
    validate_target(&abi, device_api_version)?;
    let payload = descriptor.artifact.payload.as_ref();
    if payload.len() < SPIRV_HEADER_WORDS * 4 || !payload.len().is_multiple_of(4) {
        return Err(rejected(AshShaderError::MalformedSpirvPayloadLength {
            byte_len: payload.len(),
        }));
    }
    let magic = u32::from_le_bytes(payload[0..4].try_into().expect("four-byte slice"));
    if magic != SPIRV_MAGIC {
        return Err(rejected(AshShaderError::InvalidSpirvMagic { magic }));
    }
    let header_version = u32::from_le_bytes(payload[4..8].try_into().expect("four-byte slice"));
    let payload_version = [
        ((header_version >> 16) & 0xff) as u16,
        ((header_version >> 8) & 0xff) as u16,
    ];
    if payload_version != abi.target.spirv_version {
        return Err(rejected(AshShaderError::SpirvPayloadVersionMismatch {
            payload_version,
            abi_version: abi.target.spirv_version,
        }));
    }
    let words =
        ash::util::read_spv(&mut Cursor::new(payload)).map_err(|error| rejected(AshShaderError::ReadSpirv(error)))?;
    validate_spirv_declarations(&words, environment)?;
    use sha2::{Digest, Sha256};
    if <[u8; 32]>::from(Sha256::digest(payload)) != abi.reflection.payload_digest {
        return Err(rejected(AshShaderError::ReflectionPayloadDigestMismatch));
    }
    let missing_features = abi.reflection.required_features.difference(environment.features);
    let missing_sample_rate_shading = abi.reflection.requires_sample_rate_shading && !environment.sample_rate_shading;
    if !missing_features.is_empty() || missing_sample_rate_shading {
        return Err(rejected(AshShaderError::MissingRequiredDeviceFeatures {
            missing_features,
            missing_sample_rate_shading,
        }));
    }
    let entry_points = abi
        .shader
        .entry_points
        .into_iter()
        .zip(abi.reflection.entries)
        .map(|(abi, reflection)| NativeShaderEntry {
            abi,
            bindings: reflection.bindings,
            sampling_pairs: reflection.sampling_pairs,
            interface: reflection.interface,
        })
        .collect();
    Ok((entry_points, words))
}

fn validate_spirv_declarations(words: &[u32], environment: &ShaderEnvironment) -> RhiResult<()> {
    let mut index = SPIRV_HEADER_WORDS;
    while index < words.len() {
        let instruction = words[index];
        let word_count = usize::from((instruction >> 16) as u16);
        if word_count == 0 || index.saturating_add(word_count) > words.len() {
            return Err(rejected(AshShaderError::TruncatedSpirvInstructionStream));
        }
        if instruction & 0xffff == spirv::Op::Capability as u32 {
            if word_count != 2 {
                return Err(rejected(AshShaderError::MalformedSpirvCapabilityInstruction {
                    word_count,
                }));
            }
            let raw = words[index + 1];
            let capability = spirv::Capability::from_u32(raw)
                .ok_or_else(|| rejected(AshShaderError::UnknownSpirvCapability { raw }))?;
            if !environment.allows(capability) {
                return Err(rejected(AshShaderError::DisabledSpirvCapability { capability }));
            }
        }
        index += word_count;
    }
    Ok(())
}

fn validate_target(abi: &AshBackendAbi, device_api_version: u32) -> RhiResult<()> {
    let [major, minor, patch] = abi.target.api_version;
    if major > 0x7f || minor > 0x03ff || patch > 0x0fff {
        return Err(rejected(AshShaderError::TargetApiVersionOutOfRange {
            api_version: abi.target.api_version,
        }));
    }
    let target_api = vk::make_api_version(0, u32::from(major), u32::from(minor), u32::from(patch));
    if target_api < vk::API_VERSION_1_1 || target_api > device_api_version {
        return Err(rejected(AshShaderError::UnsupportedTargetApiVersion {
            target: abi.target.api_version,
            device_api_version,
        }));
    }
    let maximum_spirv = if target_api >= vk::API_VERSION_1_2 {
        [1, 5]
    } else {
        [1, 3]
    };
    if abi.target.spirv_version < [1, 0] || abi.target.spirv_version > maximum_spirv {
        return Err(rejected(AshShaderError::UnsupportedTargetSpirvVersion {
            spirv_version: abi.target.spirv_version,
            api_version: abi.target.api_version,
            max_spirv_version: maximum_spirv,
        }));
    }
    Ok(())
}

fn rejected(error: AshShaderError) -> RhiError {
    error.into_rhi()
}

#[cfg(test)]
#[path = "../tests/vulkan/shaders/test_fixtures/mod.rs"]
mod test_fixtures;

#[cfg(test)]
pub(super) use test_fixtures::{
    test_compute_shader_descriptor, test_point_render_shader_descriptor, test_render_shader_descriptor,
    test_storage_compute_shader_descriptor,
};

#[cfg(test)]
#[path = "../tests/vulkan/shaders/mod.rs"]
mod tests;

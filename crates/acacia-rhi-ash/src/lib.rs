mod abi;
mod vulkan;

pub use abi::VulkanShaderReflection;
#[cfg(any(feature = "authoring", test))]
pub use abi::encode_ash_backend_abi;
pub use abi::{
    AshAbiError, AshBackendAbi, VulkanBindingMap, VulkanBufferBindingRequirement,
    VulkanEntryPointExtension, VulkanSizedBinding, VulkanTarget, decode_ash_backend_abi,
};
pub use vulkan::shader_interfaces::{
    ShaderEntryInterface, ShaderInterpolation, ShaderLocationIo, ShaderNumericType, ShaderSampling,
    ShaderScalar, ShaderScalarKind,
};
#[cfg(any(feature = "authoring", test))]
pub use vulkan::shader_reflection::bake_ash_shader_reflection;
pub use vulkan::shader_reflection::{
    ShaderBinding, ShaderBindingArray, ShaderBindingKey, ShaderBindingType, ShaderSamplingPair,
    ShaderTextureClass, VulkanEntryReflection,
};
pub use vulkan::{
    AshBackendFactory, Av1DecodeCapabilities, VulkanInterop, video_decode_profile_support,
};

mod abi;
mod vulkan;

#[cfg(any(feature = "authoring", test))]
pub use abi::encode_ash_backend_abi;
pub use abi::VulkanShaderReflection;
pub use abi::{
    decode_ash_backend_abi, AshAbiError, AshBackendAbi, VulkanBindingMap,
    VulkanBufferBindingRequirement, VulkanEntryPointExtension, VulkanSizedBinding, VulkanTarget,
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
pub use vulkan::{video_decode_profile_support, AshBackendFactory, VulkanInterop};

mod abi;
mod binding_map;
mod capabilities;
mod commands;
mod descriptor_map;
mod device;
mod factory;
mod formats;
mod lifecycle;
mod pass_commands;
mod passes;
mod pipeline_bindings;
mod pipeline_shader;
mod pipelines;
mod resolver;
mod resources;
mod shader_artifact;
mod shader_reflection;
mod surface;
mod timestamps;
#[cfg(any(
    target_os = "windows",
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios"
))]
mod vulkan_interop;

#[cfg(test)]
#[path = "tests/headless_tests/mod.rs"]
mod headless_tests;

#[cfg(any(feature = "authoring", test))]
pub use abi::encode_wgpu_backend_abi;
pub use abi::{decode_wgpu_backend_abi, WgpuAbiError, WgpuBackendAbi, WgpuOverrideMap};
pub use device::graphics_api;
pub use factory::WgpuBackendFactory;
#[cfg(any(
    target_os = "windows",
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios"
))]
pub use vulkan_interop::VulkanInterop;

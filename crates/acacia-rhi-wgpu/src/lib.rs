#![recursion_limit = "256"]

mod abi;
mod binding_map;
mod capabilities;
mod commands;
mod descriptor_map;
mod device;
mod error;
mod factory;
mod formats;
mod lifecycle;
mod pass_commands;
mod passes;
mod pipeline_bindings;
#[cfg(not(target_arch = "wasm32"))]
mod pipeline_cache;
mod pipeline_shader;
mod pipelines;
mod resolver;
mod resources;
mod shader_artifact;
mod shader_reflection;
mod surface;
mod timestamps;
mod vulkan_interop;

#[cfg(test)]
#[path = "tests/headless_tests/mod.rs"]
mod headless_tests;

/// The supported format of the wgpu shader ABI header.
pub const WGPU_SHADER_ABI_VERSION: u32 = 0;

#[cfg(any(feature = "authoring", test))]
pub use abi::encode_wgpu_backend_abi;
pub use abi::{WgpuAbiError, WgpuBackendAbi, WgpuOverrideMap, decode_wgpu_backend_abi};
pub use device::graphics_api;
pub use error::WgpuShaderError;
pub use factory::WgpuBackendFactory;
#[cfg(not(target_arch = "wasm32"))]
pub use factory::shared_instance;

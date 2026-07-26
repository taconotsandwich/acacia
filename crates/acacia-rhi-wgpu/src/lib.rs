mod abi;
mod binding_map;
mod binding_validation;
mod capabilities;
mod commands;
mod descriptor_map;
mod device;
mod factory;
mod formats;
mod lifecycle;
mod pass_attachments;
mod pass_commands;
mod pass_preflight;
mod passes;
mod pipeline_bindings;
mod pipeline_shader;
mod pipeline_validation;
mod pipelines;
mod preflight;
mod resource_validation;
mod resources;
mod shader_artifact;
mod shader_reflection;
mod surface;
mod table;
mod transfer_validation;

#[cfg(test)]
mod headless_tests;

#[cfg(any(feature = "authoring", test))]
pub use abi::encode_wgpu_backend_abi;
pub use abi::{
    decode_wgpu_backend_abi, WgpuAbiError, WgpuBackendAbi, WgpuEntryPointAbi, WgpuOverrideMap,
};
pub use factory::WgpuBackendFactory;

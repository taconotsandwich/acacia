mod abi;

pub use abi::{
    decode_metal_backend_abi, encode_metal_backend_abi, MetalAbiError, MetalBackendAbi,
    MetalBindingMap, MetalEntryPointAbi, MetalSizedBinding, MetalTarget, MetalTargetEnvironment,
    MetalTargetPlatform,
};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_os = "macos"))]
mod unavailable;

#[cfg(target_os = "macos")]
pub use macos::MetalBackendFactory;
#[cfg(not(target_os = "macos"))]
pub use unavailable::MetalBackendFactory;

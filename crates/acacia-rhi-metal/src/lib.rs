mod abi;
mod error;

#[cfg(any(target_os = "macos", test))]
mod acquisition;

#[cfg(any(feature = "authoring", test))]
pub use abi::encode_metal_backend_abi;
pub use abi::{
    MetalAbiError, MetalBackendAbi, MetalBindingMap, MetalBufferBindingRequirement, MetalEntryPointExtension,
    MetalSizedBinding, MetalTarget, MetalTargetEnvironment, MetalTargetPlatform, decode_metal_backend_abi,
};
pub use error::MetalShaderError;

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "macos")]
pub use macos::MetalBackendFactory;

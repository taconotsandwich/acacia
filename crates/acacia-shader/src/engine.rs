//! What other engine crates need from a baked [`Shader`]: building one,
//! reading its variant key and compute metadata, its compute package, and its
//! codec. Scripts see the asset only as a handle.

#[cfg(feature = "compute")]
use acacia_gpu::{ComputeShaderMetadata, ComputeShaderPackage};

#[cfg(feature = "compute")]
use crate::{ComputePackageError, ShaderLibrary};
use crate::{Shader, ShaderCodecError, VariantKey};

/// A shader asset for the package `key` names, with no compute entry point.
pub fn new_shader(key: VariantKey) -> Shader {
    Shader {
        key,
        #[cfg(feature = "compute")]
        compute: None,
    }
}

/// A compute shader asset for the package `key` names, reflected as `compute`.
#[cfg(feature = "compute")]
pub fn new_shader_with_compute(key: VariantKey, compute: ComputeShaderMetadata) -> Shader {
    Shader {
        key,
        compute: Some(compute),
    }
}

/// The variant key of `shader`'s compiled package in the shader library.
pub fn shader_key(shader: &Shader) -> &VariantKey {
    &shader.key
}

/// The compute metadata of `shader`, or `None` when it has no compute entry point.
#[cfg(feature = "compute")]
pub fn shader_compute(shader: &Shader) -> Option<&ComputeShaderMetadata> {
    shader.compute.as_ref()
}

/// The compute package of `shader`: its compiled package in `library` with
/// its reflected compute metadata.
#[cfg(feature = "compute")]
pub fn shader_compute_package(
    shader: &Shader,
    library: &ShaderLibrary,
) -> Result<ComputeShaderPackage, ComputePackageError> {
    let metadata = shader
        .compute
        .as_ref()
        .ok_or_else(|| ComputePackageError::MissingComputeMetadata {
            shader: shader.key.shader.clone(),
        })?
        .clone();
    let package = library.package(&shader.key)?.clone();
    Ok(ComputeShaderPackage::new(package, metadata)?)
}

/// The baked bytes of `shader`.
#[cfg(any(feature = "authoring", test))]
pub fn encode_shader(shader: &Shader) -> Result<Vec<u8>, ShaderCodecError> {
    crate::asset::codec::encode(shader)
}

/// The shader asset baked into `bytes`.
pub fn decode_shader(bytes: &[u8]) -> Result<Shader, ShaderCodecError> {
    crate::asset::codec::decode(bytes)
}

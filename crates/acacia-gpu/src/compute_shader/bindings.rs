use std::any::Any;
use std::sync::Arc;

use acacia_core::TextureRef;
use acacia_core::engine::{TextureRefParts, texture_ref_parts};
use thiserror::Error;

use crate::handle::GpuTextureId;
use crate::texture_format::TextureFormat;

use super::{ComputeDispatchError, ComputeShaderEntry};

/// A sampled texture bound to a compute shader slot.
pub struct ComputeTextureBinding {
    /// The texture reference bound to the slot.
    pub texture: TextureRef,
    /// GPU texture resolved from an asset reference by the host system.
    /// Always `None` for runtime and render texture references.
    pub resolved: Option<GpuTextureId>,
    /// Whether `resolved` is a `TextureStore` texture owned by this binding
    /// and destroyed when the binding changes or the shader is destroyed.
    pub owns_resolved: bool,
    /// Keeps a bound asset resident for as long as the binding holds it.
    pub asset_keepalive: Option<Arc<dyn Any + Send + Sync>>,
    /// Last resolve error message for this binding, if resolution failed.
    pub resolve_error: Option<String>,
    /// True when the resolve error is permanent so the host stops retrying.
    pub resolve_failed: bool,
}

impl ComputeTextureBinding {
    pub(super) fn new(texture: TextureRef) -> Self {
        Self {
            texture,
            resolved: None,
            owns_resolved: false,
            asset_keepalive: None,
            resolve_error: None,
            resolve_failed: false,
        }
    }

    pub(super) fn is_pending_asset(&self) -> bool {
        matches!(
            texture_ref_parts(self.texture),
            TextureRefParts::Texture(_) | TextureRefParts::RenderTexture(_)
        ) && self.resolved.is_none()
            && !self.resolve_failed
    }
}

/// Why an input of a compute shader could not be found or set.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ComputeInputError {
    #[error("invalid compute shader handle")]
    InvalidShaderHandle,

    #[error("no kernel of the compute shader uses an input '{name}'")]
    InputNotFound { name: String },

    #[error("the input belongs to another compute shader")]
    ForeignInput,

    #[error("compute shader input '{name}' is not {expected}")]
    InputTypeMismatch { name: String, expected: &'static str },

    #[error("compute shader values must be finite, which one for input '{name}' is not")]
    NonFiniteValue { name: String },

    #[error("compute shader input '{name}' cannot be set to a destroyed compute buffer")]
    InvalidBuffer { name: String },

    #[error("compute shader input '{name}' cannot be set to a nil texture")]
    NilTexture { name: String },

    #[error("storage texture input '{name}' declares {expected:?}, but the texture is {found:?}")]
    StorageFormatMismatch {
        name: String,
        expected: TextureFormat,
        found: TextureFormat,
    },

    #[error("storage texture input '{name}' takes a single-sample texture")]
    MultisampledStorageTexture { name: String },

    #[error("storage texture input '{name}' cannot be set to a destroyed render texture")]
    InvalidRenderTexture { name: String },
}

/// Checks that `texture` can be bound to the sampled texture input `name`.
pub(super) fn check_set_texture(
    entry: &ComputeShaderEntry,
    name: &str,
    texture: TextureRef,
) -> Result<(), ComputeInputError> {
    if !entry.texture_layouts.iter().any(|layout| layout.name == name) {
        return Err(ComputeInputError::InputTypeMismatch {
            name: name.to_string(),
            expected: "a sampled texture",
        });
    }
    if texture.is_nil() {
        return Err(ComputeInputError::NilTexture { name: name.to_string() });
    }
    Ok(())
}

/// Checks that a render texture with `format` and `sample_count` can be bound
/// to the write-only storage texture input `name`.
pub(super) fn check_set_storage_texture(
    entry: &ComputeShaderEntry,
    name: &str,
    format: TextureFormat,
    sample_count: u32,
) -> Result<(), ComputeInputError> {
    let layout = entry
        .storage_texture_layouts
        .iter()
        .find(|layout| layout.name == name)
        .ok_or_else(|| ComputeInputError::InputTypeMismatch {
            name: name.to_string(),
            expected: "a storage texture",
        })?;
    if sample_count != 1 {
        return Err(ComputeInputError::MultisampledStorageTexture { name: name.to_string() });
    }
    if format != layout.format {
        return Err(ComputeInputError::StorageFormatMismatch {
            name: name.to_string(),
            expected: layout.format,
            found: format,
        });
    }
    Ok(())
}

/// Why a compute shader has no such kernel, or a dispatch of one cannot be
/// queued.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ComputeQueueError {
    #[error("invalid compute shader handle")]
    InvalidShaderHandle,

    #[error("compute shader has no kernel '{name}'")]
    KernelNotFound { name: String },

    #[error("the kernel belongs to another compute shader")]
    ForeignKernel,

    #[error("dispatch workgroup counts must be positive")]
    EmptyGroupCount,

    #[error("compute shader input '{name}', which the kernel uses, is not set")]
    InputNotSet { name: String },

    #[error("invalid indirect arguments compute buffer handle")]
    InvalidIndirectBuffer,

    #[error("indirect arguments offset {offset} is not a multiple of 4")]
    MisalignedIndirectOffset { offset: u64 },

    #[error("indirect arguments at offset {offset} do not fit in a {size}-byte buffer")]
    IndirectArgumentsOutOfRange { offset: u64, size: u64 },
}

pub(super) fn dispatch_error_key(error: &ComputeDispatchError) -> (String, String) {
    match error {
        ComputeDispatchError::Queue(error) => (String::new(), error.to_string()),
        ComputeDispatchError::MissingShaderModule => (String::new(), "missing_shader_module".to_string()),
        ComputeDispatchError::InvalidBufferHandle { name } => (name.clone(), "invalid_buffer_handle".to_string()),
        ComputeDispatchError::InvalidTextureHandle { name } => (name.clone(), "invalid_texture_handle".to_string()),
        ComputeDispatchError::TextureAssetUnresolved { name, reason } => (name.clone(), reason.clone()),
        ComputeDispatchError::InvalidStorageTextureHandle { name } => {
            (name.clone(), "invalid_storage_texture_handle".to_string())
        }
        ComputeDispatchError::MultisampledStorageTexture { name } => {
            (name.clone(), "multisampled_storage_texture".to_string())
        }
        ComputeDispatchError::StorageTextureFormatMismatch { name, expected, found } => (
            name.clone(),
            format!("storage_texture_format_mismatch:{expected:?}:{found:?}"),
        ),
        ComputeDispatchError::EmptyUniformData { name } => (name.clone(), "empty_uniform_data".to_string()),
        ComputeDispatchError::DuplicateBinding { binding } => (binding.to_string(), "duplicate_binding".to_string()),
        ComputeDispatchError::UnsupportedBinding { name, reason } => (name.clone(), reason.clone()),
        ComputeDispatchError::Gpu(gpu_error) => (String::new(), gpu_error.to_string()),
    }
}

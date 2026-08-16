use thiserror::Error;

use crate::{BackendId, ObjectKind, TextureFormat, TextureFormatFeatures, TextureUsages};

pub type RhiResult<T> = Result<T, RhiError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceIssue {
    Outdated,
    Lost,
    Timeout,
    OutOfMemory,
}

#[derive(Debug, Error)]
pub enum RhiError {
    #[error("backend {backend:?} has no adapter at index {adapter_index}")]
    AdapterNotFound {
        backend: BackendId,
        adapter_index: u32,
    },
    #[error("backend {backend:?} rejected the device request: {reason}")]
    DeviceRequestRejected { backend: BackendId, reason: String },
    #[error("required graphics feature is unavailable: {feature}")]
    RequiredFeatureMissing { feature: &'static str },
    #[error(
        "required graphics limit {name}={required} is not satisfied by supported value {supported}"
    )]
    LimitExceeded {
        name: &'static str,
        required: u64,
        supported: u64,
    },
    #[error(
        "required texture format {format:?} is unsupported: required usages {required_usages:?}, supported usages {supported_usages:?}, required features {required_features:?}, supported features {supported_features:?}"
    )]
    RequiredFormatUnsupported {
        format: TextureFormat,
        required_usages: TextureUsages,
        supported_usages: TextureUsages,
        required_features: TextureFormatFeatures,
        supported_features: TextureFormatFeatures,
    },
    #[error("invalid {kind:?} handle {bits:#018x}")]
    InvalidHandle { kind: ObjectKind, bits: u64 },
    #[error("invalid descriptor for {object}: {reason}")]
    InvalidDescriptor {
        object: &'static str,
        reason: String,
    },
    #[error("invalid submission operation {operation}, command {command:?}: {reason}")]
    InvalidCommand {
        operation: usize,
        command: Option<usize>,
        reason: String,
    },
    #[error("resource usage is incompatible with the requested operation: {reason}")]
    UsageMismatch { reason: String },
    #[error("surface operation failed: {0:?}")]
    Surface(SurfaceIssue),
    #[error("graphics device was lost: {reason}")]
    DeviceLost { reason: String },
    #[error("shader artifact was rejected: {reason}")]
    ShaderRejected { reason: String },
    #[error("graphics operation is unsupported: {operation}")]
    Unsupported { operation: &'static str },
    #[error("graphics resource allocation failed: {reason}")]
    ResourceExhausted { reason: String },
    #[error("backend {backend:?} failed with code {code}: {message}")]
    Backend {
        backend: BackendId,
        code: String,
        message: String,
    },
}

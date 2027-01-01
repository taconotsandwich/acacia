use acacia_gpu::TextureFormat;

/// Why a runtime texture call from a Rust script failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum RuntimeTextureError {
    /// The world lacks the named resource that runtime textures need.
    #[error("the world has no {0}, which runtime textures need")]
    MissingResource(&'static str),

    #[error("a runtime texture needs a non-zero width and height, not {width}x{height}")]
    ZeroSize { width: u32, height: u32 },

    #[error("{format:?} is not a runtime texture format")]
    UnsupportedFormat { format: TextureFormat },

    #[error("a {width}x{height} {format:?} texture has more bytes than this machine can address")]
    SizeOverflow {
        width: u32,
        height: u32,
        format: TextureFormat,
    },

    #[error("a {width}x{height} texture is larger than this device's textures, at most {limit} texels on a side")]
    SideOverLimit { width: u32, height: u32, limit: u32 },

    #[error("the {bytes} bytes of a {width}x{height} texture could not be allocated")]
    Allocation { width: u32, height: u32, bytes: usize },

    #[error("the runtime texture handle no longer names a live texture")]
    InvalidHandle,

    #[error("pixel ({x}, {y}) is outside the runtime texture")]
    PixelOutOfBounds { x: u32, y: u32 },

    #[error("expected {expected} pixel bytes, found {found}")]
    DataLengthMismatch { expected: usize, found: usize },
}

impl From<acacia_gpu::RuntimeTextureError> for RuntimeTextureError {
    fn from(error: acacia_gpu::RuntimeTextureError) -> Self {
        match error {
            acacia_gpu::RuntimeTextureError::ZeroSize { width, height } => Self::ZeroSize { width, height },
            acacia_gpu::RuntimeTextureError::UnsupportedFormat { format } => Self::UnsupportedFormat { format },
            acacia_gpu::RuntimeTextureError::SizeOverflow { width, height, format } => {
                Self::SizeOverflow { width, height, format }
            }
            acacia_gpu::RuntimeTextureError::SideOverLimit { width, height, limit } => {
                Self::SideOverLimit { width, height, limit }
            }
            acacia_gpu::RuntimeTextureError::Allocation { width, height, bytes } => {
                Self::Allocation { width, height, bytes }
            }
        }
    }
}

/// Why a render texture call from a Rust script failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum RuntimeRenderTextureError {
    /// The world lacks the named resource that render textures need.
    #[error("the world has no {0}, which render textures need")]
    MissingResource(&'static str),

    #[error("a render texture needs a non-zero width and height, not {width}x{height}")]
    ZeroSize { width: u32, height: u32 },

    #[error("{format:?} is not a render texture format")]
    UnsupportedFormat { format: TextureFormat },

    #[error(
        "a {width}x{height} render texture is larger than this device's textures, at most {limit} texels on a side"
    )]
    SideOverLimit { width: u32, height: u32, limit: u32 },

    #[error("{sample_count} is not a supported sample count (expected 1, 2, 4 or 8)")]
    InvalidSampleCount { sample_count: u32 },
}

impl From<acacia_gpu::RuntimeRenderTextureError> for RuntimeRenderTextureError {
    fn from(error: acacia_gpu::RuntimeRenderTextureError) -> Self {
        match error {
            acacia_gpu::RuntimeRenderTextureError::ZeroSize { width, height } => Self::ZeroSize { width, height },
            acacia_gpu::RuntimeRenderTextureError::UnsupportedFormat { format } => Self::UnsupportedFormat { format },
            acacia_gpu::RuntimeRenderTextureError::SideOverLimit { width, height, limit } => {
                Self::SideOverLimit { width, height, limit }
            }
            acacia_gpu::RuntimeRenderTextureError::InvalidSampleCount { sample_count } => {
                Self::InvalidSampleCount { sample_count }
            }
        }
    }
}

/// Why a screen capture call from a Rust script failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ScreenCaptureError {
    /// The world lacks the named resource that screen captures need.
    #[error("the world has no {0}, which screen captures need")]
    MissingResource(&'static str),

    /// The screen capture request was already released.
    #[error("the screen capture request has already been released")]
    AlreadyReleased,

    /// The underlying readback handle is no longer present in the registry.
    #[error("the screen capture handle no longer names a live capture")]
    InvalidHandle,

    /// The capture has not been taken or has not finished reading back yet.
    #[error("the screen capture is not ready yet")]
    NotReady,

    /// Uploading the captured pixels into a [`crate::RuntimeTexture`] failed.
    #[error("{0}")]
    RuntimeTexture(#[from] RuntimeTextureError),
}

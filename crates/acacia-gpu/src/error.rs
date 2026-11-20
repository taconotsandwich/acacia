/// Errors that can occur during GPU resource operations.
#[derive(Debug, thiserror::Error)]
pub enum GpuError {
    #[error("pipeline compilation is pending")]
    PipelineNotReady,

    #[error("no linked graphics backend exposed a suitable adapter: {0}")]
    NoAdapter(crate::selection::SelectionFailure),

    #[error("graphics backend is invalid: {0}")]
    InvalidBackend(String),

    #[error("graphics backend '{0}' is not linked into this build")]
    UnlinkedBackend(crate::selection::GraphicsBackendPreference),

    #[error("graphics operation failed: {0}")]
    Rhi(#[from] acacia_rhi::RhiError),

    #[error("surface has no supported frame format: {0}")]
    UnsupportedSurfaceFormat(String),

    #[error("shader compilation failed: {0}")]
    ShaderCompilation(String),

    #[error("invalid {kind} handle: index={index} expected gen={expected} actual gen={actual}")]
    InvalidHandle {
        kind: &'static str,
        index: u32,
        expected: u32,
        actual: u32,
    },

    #[error("invalid texture mip level {level}; texture has {mip_count} mip levels")]
    InvalidTextureMip { level: u32, mip_count: u32 },

    #[error("graphics command recording failed: {0}")]
    Command(String),

    #[error("gpu adapter policy error: {0}")]
    AdapterPolicy(String),
}

impl GpuError {
    /// What a surface reported when an operation on it failed, such as a
    /// frame that could not be acquired.
    #[must_use]
    pub fn surface_issue(&self) -> Option<acacia_rhi::SurfaceIssue> {
        match self {
            Self::Rhi(acacia_rhi::RhiError::Surface(issue)) => Some(*issue),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "tests/error/mod.rs"]
mod tests;

#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum RenderGraphError {
    /// Resource name was not found in the graph.
    #[error("resource not found: \"{0}\"")]
    ResourceNotFound(String),

    #[error("resource \"{0}\" is not a texture")]
    ResourceNotTexture(String),

    #[error("resource \"{0}\" is not a buffer")]
    ResourceNotBuffer(String),

    /// Returned by `compile()` if a live pass reads a non-imported resource
    /// that has no writer.
    #[error("resource \"{0}\" has no writer pass")]
    ResourceNotWritten(String),

    /// Returned by `compile()` when a registered pass writes a non-output
    /// resource that no other pass reads.
    #[error("pass \"{pass}\" writes resource \"{resource}\" but no pass reads it")]
    OrphanWriter { pass: String, resource: String },

    #[error("render graph contains a cycle")]
    CyclicDependency,

    #[error("no output resource set (call graph.set_output())")]
    NoOutput,

    #[error("duplicate resource: \"{0}\"")]
    DuplicateResource(String),

    /// Returned by `execute()` when a pass samples a multisampled depth but
    /// the world holds no [`crate::DepthResolveGpu`] to resolve it.
    #[error("a pass samples multisampled depth \"{0}\" but no depth resolve is installed")]
    DepthResolveUnavailable(String),

    #[error("gpu error: {detail}")]
    GpuFailure { detail: String },

    #[error("render graph handle is invalid or belongs to another graph")]
    InvalidHandle,

    #[error("invalid render graph target or pass name: \"{name}\"")]
    InvalidTargetName { name: String },

    #[error("invalid texture dimensions: {width}x{height}")]
    InvalidDimensions { width: u32, height: u32 },

    #[error("invalid mip level count: {mip_levels}")]
    InvalidMipLevels { mip_levels: u32 },

    #[error("invalid texture scale: {scale}")]
    InvalidScale { scale: f32 },

    #[error("invalid texture sample count: {sample_count}")]
    InvalidSampleCount { sample_count: u32 },

    #[error("invalid buffer size: {size}")]
    InvalidSize { size: u64 },

    #[error("the numbers of a clear color or a blit tint must be finite")]
    InvalidColor,

    #[error("depth clear value must be finite and in [0.0, 1.0]: {depth}")]
    InvalidDepth { depth: f32 },

    #[error("blur sigma must be finite and greater than zero: {sigma}")]
    InvalidSigma { sigma: f32 },

    #[error("incompatible render target \"{target}\": {reason}")]
    IncompatibleTarget { target: String, reason: &'static str },

    #[error("source and destination texture must differ: \"{target}\"")]
    SameSourceAndDestination { target: String },

    #[error("the compute kernel belongs to another shader than the dispatch names")]
    ForeignKernel,

    #[error("a compute pass sets an input of a shader that it does not dispatch")]
    ForeignInput,

    #[error("invalid compute workgroup dimensions: ({x}, {y}, {z})")]
    InvalidWorkgroups { x: u32, y: u32, z: u32 },

    #[error("invalid pass global or keyword name: \"{name}\"")]
    InvalidParameterName { name: String },

    #[error("non-finite pass global value for \"{name}\"")]
    InvalidParameterValue { name: String },

    #[error("invalid draw mesh instance count: {count}")]
    InvalidInstanceCount { count: u32 },

    #[error("unsupported render graph operation: {reason}")]
    UnsupportedOperation { reason: &'static str },
}

impl RenderGraphError {
    pub(crate) const fn code(&self) -> u32 {
        match self {
            Self::ResourceNotFound(_) => 0,
            Self::ResourceNotTexture(_) => 1,
            Self::ResourceNotBuffer(_) => 2,
            Self::ResourceNotWritten(_) => 3,
            Self::OrphanWriter { .. } => 4,
            Self::CyclicDependency => 5,
            Self::NoOutput => 6,
            Self::DuplicateResource(_) => 7,
            Self::DepthResolveUnavailable(_) => 8,
            Self::GpuFailure { .. } => 9,
            Self::InvalidHandle => 10,
            Self::InvalidTargetName { .. } => 11,
            Self::InvalidDimensions { .. } => 12,
            Self::InvalidMipLevels { .. } => 13,
            Self::InvalidScale { .. } => 14,
            Self::InvalidSampleCount { .. } => 15,
            Self::InvalidSize { .. } => 16,
            Self::InvalidColor => 17,
            Self::InvalidDepth { .. } => 18,
            Self::InvalidSigma { .. } => 19,
            Self::IncompatibleTarget { .. } => 20,
            Self::SameSourceAndDestination { .. } => 21,
            Self::ForeignKernel => 22,
            Self::ForeignInput => 23,
            Self::InvalidWorkgroups { .. } => 24,
            Self::InvalidParameterName { .. } => 25,
            Self::InvalidParameterValue { .. } => 26,
            Self::InvalidInstanceCount { .. } => 27,
            Self::UnsupportedOperation { .. } => 28,
        }
    }
}

#[cfg(test)]
#[path = "tests/error/mod.rs"]
mod tests;

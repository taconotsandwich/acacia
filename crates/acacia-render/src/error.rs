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

    #[error("graph buffer usage must include at least one flag")]
    InvalidBufferUsage,

    #[error("color components must be finite")]
    InvalidColor,

    #[error("depth clear value must be finite and in [0.0, 1.0]: {depth}")]
    InvalidDepth { depth: f32 },

    #[error("blur sigma must be finite and greater than zero: {sigma}")]
    InvalidSigma { sigma: f32 },

    #[error("incompatible render target \"{target}\": {reason}")]
    IncompatibleTarget { target: String, reason: &'static str },

    #[error("source and destination texture must differ: \"{target}\"")]
    SameSourceAndDestination { target: String },

    #[error("invalid compute kernel name: \"{name}\"")]
    InvalidKernelName { name: String },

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

#[cfg(test)]
#[path = "tests/error/mod.rs"]
mod tests;

use acacia_gpu::GpuError;

#[derive(Debug, thiserror::Error)]
pub enum RenderGraphError {
    /// Reserved for future use. Currently, the builder API panics on missing
    /// resources during graph construction (programmer error). This variant
    /// exists for callers that may validate resource names before building.
    #[error("resource not found: \"{0}\"")]
    ResourceNotFound(String),

    #[error("resource \"{0}\" is not a texture")]
    ResourceNotTexture(String),

    /// Returned by `compile()` if a live pass reads a non-imported resource
    /// that has no writer. Currently unreachable through the public builder
    /// API (which always sets a writer), but guards against internal
    /// inconsistencies.
    #[error("resource \"{0}\" has no writer pass")]
    ResourceNotWritten(String),

    /// Returned by `compile()` when a registered pass writes a non-output
    /// resource that no other pass reads.
    ///
    /// Rejects registering the `ssao` pass without a consumer of
    /// `ao_blurred`.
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

    #[error("gpu error: {0}")]
    Gpu(#[from] GpuError),
}

#[cfg(test)]
#[path = "tests/error/mod.rs"]
mod tests;

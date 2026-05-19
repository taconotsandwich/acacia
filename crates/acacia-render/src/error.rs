use acacia_gpu::GpuError;

#[derive(Debug, thiserror::Error)]
pub enum RenderGraphError {
    /// Reserved for future use. Currently, the builder API panics on missing
    /// resources during graph construction (programmer error). This variant
    /// exists for callers that may validate resource names before building.
    #[error("resource not found: \"{0}\"")]
    ResourceNotFound(String),

    /// Returned by `compile()` if a live pass reads a non-imported resource
    /// that has no writer. Currently unreachable through the public builder
    /// API (which always sets a writer), but guards against internal
    /// inconsistencies.
    #[error("resource \"{0}\" has no writer pass")]
    ResourceNotWritten(String),

    #[error("render graph contains a cycle")]
    CyclicDependency,

    #[error("no output resource set (call graph.set_output())")]
    NoOutput,

    #[error("duplicate resource: \"{0}\"")]
    DuplicateResource(String),

    #[error("gpu error: {0}")]
    Gpu(#[from] GpuError),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resource_not_found_display() {
        let err = RenderGraphError::ResourceNotFound("albedo".into());
        assert_eq!(format!("{err}"), "resource not found: \"albedo\"");
    }

    #[test]
    fn resource_not_written_display() {
        let err = RenderGraphError::ResourceNotWritten("depth".into());
        assert_eq!(format!("{err}"), "resource \"depth\" has no writer pass");
    }

    #[test]
    fn cyclic_dependency_display() {
        let err = RenderGraphError::CyclicDependency;
        assert_eq!(format!("{err}"), "render graph contains a cycle");
    }

    #[test]
    fn no_output_display() {
        let err = RenderGraphError::NoOutput;
        assert!(format!("{err}").contains("no output"));
    }

    #[test]
    fn duplicate_resource_display() {
        let err = RenderGraphError::DuplicateResource("hdr".into());
        assert_eq!(format!("{err}"), "duplicate resource: \"hdr\"");
    }

    #[test]
    fn gpu_error_wrapping() {
        let gpu_err = GpuError::NoAdapter;
        let err = RenderGraphError::Gpu(gpu_err);
        assert!(format!("{err}").contains("gpu error"));
    }
}

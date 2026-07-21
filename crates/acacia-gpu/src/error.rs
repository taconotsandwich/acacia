/// Errors that can occur during GPU resource operations.
#[derive(Debug, thiserror::Error)]
pub enum GpuError {
    #[error("no linked graphics backend exposed a suitable adapter: {0}")]
    NoAdapter(crate::selection::SelectionFailure),

    #[error("graphics backend '{0}' is not linked into this build")]
    BackendNotLinked(String),

    #[error("no graphics backend is linked into this build")]
    NoBackendLinked,

    #[error("graphics backend registration is invalid: {0}")]
    InvalidBackendRegistration(String),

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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_adapter_display() {
        let err = GpuError::NoAdapter(crate::selection::SelectionFailure {
            diagnostics: crate::selection::SelectionDiagnostics::default(),
        });
        assert_eq!(
            format!("{err}"),
            "no linked graphics backend exposed a suitable adapter: no adapter attempts were recorded"
        );
    }

    #[test]
    fn invalid_handle_display() {
        let err = GpuError::InvalidHandle {
            kind: "buffer",
            index: 5,
            expected: 3,
            actual: 2,
        };
        let msg = format!("{err}");
        assert!(msg.contains("buffer"));
        assert!(msg.contains("5"));
        assert!(msg.contains("3"));
        assert!(msg.contains("2"));
    }

    #[test]
    fn shader_compilation_display() {
        let err = GpuError::ShaderCompilation("syntax error at line 5".to_string());
        let msg = format!("{err}");
        assert!(msg.contains("syntax error at line 5"));
    }
}

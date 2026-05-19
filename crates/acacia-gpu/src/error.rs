/// Errors that can occur during GPU resource operations.
#[derive(Debug, thiserror::Error)]
pub enum GpuError {
    #[error("no suitable GPU adapter found")]
    NoAdapter,

    #[error("device request failed: {0}")]
    DeviceRequest(#[from] wgpu::RequestDeviceError),

    #[error("surface error: {0}")]
    Surface(#[from] wgpu::CreateSurfaceError),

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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_adapter_display() {
        let err = GpuError::NoAdapter;
        assert_eq!(format!("{err}"), "no suitable GPU adapter found");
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

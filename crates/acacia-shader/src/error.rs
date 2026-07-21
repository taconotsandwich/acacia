/// Errors that can occur during shader preprocessing and compilation.
#[derive(Debug, thiserror::Error)]
pub enum ShaderError {
    #[error("baked shader variant '{shader}' [{defines}] is not linked")]
    PackageNotFound { shader: String, defines: String },

    #[error("GPU rejected a baked shader package: {0}")]
    Gpu(#[from] acacia_gpu::GpuError),

    #[cfg(feature = "authoring")]
    #[error("import not found: \"{path}\"")]
    ImportNotFound { path: String },

    #[cfg(feature = "authoring")]
    #[error("circular import detected: {chain}")]
    CircularImport { chain: String },

    #[cfg(feature = "authoring")]
    #[error("unclosed #ifdef at end of \"{file}\"")]
    UnclosedIfdef { file: String },

    #[cfg(feature = "authoring")]
    #[error("unexpected #else without matching #ifdef in \"{file}\" at line {line}")]
    UnexpectedElse { file: String, line: u32 },

    #[cfg(feature = "authoring")]
    #[error("unexpected #endif without matching #ifdef in \"{file}\" at line {line}")]
    UnexpectedEndif { file: String, line: u32 },

    #[cfg(feature = "authoring")]
    #[error("invalid #define name \"{name}\" in \"{file}\" at line {line}: names must be valid identifiers (start with letter or underscore, contain only alphanumeric or underscore)")]
    InvalidDefine {
        name: String,
        file: String,
        line: u32,
    },

    #[cfg(feature = "authoring")]
    #[error("shader compilation failed:\n{message}")]
    Compilation { message: String },

    #[cfg(feature = "authoring")]
    #[error("source provider error: {message}")]
    Provider { message: String },
}

#[cfg(all(test, feature = "authoring"))]
mod tests {
    use super::*;

    #[test]
    fn error_display_import_not_found() {
        let err = ShaderError::ImportNotFound {
            path: "shaders/common.wgsl".to_string(),
        };
        assert_eq!(err.to_string(), "import not found: \"shaders/common.wgsl\"");
    }

    #[test]
    fn error_display_circular_import() {
        let err = ShaderError::CircularImport {
            chain: "a.wgsl -> b.wgsl -> a.wgsl".to_string(),
        };
        assert_eq!(
            err.to_string(),
            "circular import detected: a.wgsl -> b.wgsl -> a.wgsl"
        );
    }
}

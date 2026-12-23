use super::*;

#[test]
fn error_display_gpu_reports_underlying_gpu_error() {
    let pending = ShaderError::Gpu(acacia_gpu::GpuError::PipelineNotReady);
    assert_eq!(pending.to_string(), "pipeline compilation is pending");

    let compile = ShaderError::Gpu(acacia_gpu::GpuError::ShaderCompilation("invalid entry".into()));
    assert_eq!(compile.to_string(), "shader compilation failed: invalid entry");
}

#[test]
fn only_a_pipeline_still_compiling_is_not_ready() {
    assert!(ShaderError::Gpu(acacia_gpu::GpuError::PipelineNotReady).is_pipeline_not_ready());
    assert!(!ShaderError::Gpu(acacia_gpu::GpuError::ShaderCompilation("invalid entry".into())).is_pipeline_not_ready());
    let missing = ShaderError::PackageNotFound {
        shader: "missing".into(),
        defines: String::new(),
    };
    assert!(!missing.is_pipeline_not_ready());
}

#[cfg(feature = "authoring")]
#[test]
fn error_display_import_not_found() {
    let err = ShaderError::ImportNotFound {
        path: "shaders/common.wgsl".to_string(),
    };
    assert_eq!(err.to_string(), "import not found: \"shaders/common.wgsl\"");
}

#[cfg(feature = "authoring")]
#[test]
fn error_display_circular_import() {
    let err = ShaderError::CircularImport {
        chain: "a.wgsl -> b.wgsl -> a.wgsl".to_string(),
    };
    assert_eq!(err.to_string(), "circular import detected: a.wgsl -> b.wgsl -> a.wgsl");
}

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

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

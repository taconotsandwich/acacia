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

#[test]
fn surface_issue_names_what_a_surface_reported() {
    use acacia_rhi::{RhiError, SurfaceIssue};

    for issue in [
        SurfaceIssue::Outdated,
        SurfaceIssue::Lost,
        SurfaceIssue::Timeout,
        SurfaceIssue::OutOfMemory,
    ] {
        assert_eq!(
            GpuError::Rhi(RhiError::Surface(issue)).surface_issue(),
            Some(issue)
        );
    }
    let lost_device = GpuError::Rhi(RhiError::DeviceLost {
        reason: "reset".to_string(),
    });
    assert_eq!(lost_device.surface_issue(), None);
    assert_eq!(
        GpuError::Command("closed".to_string()).surface_issue(),
        None
    );
}

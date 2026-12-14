use super::*;

#[test]
fn detect_failure_flags_render_errors_and_crashes() {
    assert_eq!(detect_failure("INFO starting Acacia project 'demo'\n"), None);
    assert_eq!(
        detect_failure("ERROR failed to present surface frame for window 1: lost\n"),
        Some("ERROR failed to present surface frame for window 1: lost")
    );
    assert_eq!(
        detect_failure("Terminating app due to uncaught exception 'NSInternalInconsistencyException'"),
        Some("Terminating app due to uncaught exception 'NSInternalInconsistencyException'")
    );
}

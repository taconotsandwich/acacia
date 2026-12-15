use super::*;
use acacia_process_supervisor::{ProcessRunError, ProcessRunErrorKind};

fn canceled() -> ProcessRunError {
    acacia_process_supervisor::check_cancellation("compile scripts", None, &|| true).unwrap_err()
}

fn failed_cleanup() -> BuildError {
    ProcessRunError::cleanup_failure("stop import workers", "driver retained output pipe").into()
}

#[test]
fn successful_importing_cannot_hide_failed_retirement() {
    let result = finish(Ok("prepared data"), Err(failed_cleanup())).unwrap_err();
    let BuildError::Process(process) = result else {
        panic!("cleanup lost its type")
    };
    assert!(!process.cleanup_complete);
    assert!(process.to_string().contains("driver retained output pipe"));
}

#[test]
fn cancellation_after_importing_is_reported_even_when_cleanup_succeeds() {
    let result = finish(Ok("prepared data"), Err(canceled().into())).unwrap_err();
    let BuildError::Process(process) = result else {
        panic!("cancellation lost its type")
    };
    assert_eq!(process.kind, ProcessRunErrorKind::Canceled);
    assert!(process.cleanup_complete);
}

#[test]
fn shutdown_preserves_the_primary_cancellation_and_both_output_streams() {
    let mut primary = canceled();
    primary.stdout = b"compiler output".to_vec();
    primary.stderr = b"compiler diagnostic".to_vec();
    let result = finish::<()>(Err(primary.into()), Err(failed_cleanup())).unwrap_err();
    let BuildError::Process(process) = result else {
        panic!("cancellation lost its type")
    };
    assert_eq!(process.kind, ProcessRunErrorKind::Canceled);
    assert!(!process.cleanup_complete);
    assert_eq!(process.stdout, b"compiler output");
    let diagnostics = String::from_utf8_lossy(&process.stderr);
    assert!(diagnostics.contains("compiler diagnostic"));
    assert!(diagnostics.contains("driver retained output pipe"));
}

#[test]
fn a_regular_build_error_is_retained_alongside_cleanup_failure() {
    let result = finish::<()>(
        Err(BuildError::Io(std::io::Error::other("invalid source asset"))),
        Err(failed_cleanup()),
    )
    .unwrap_err();
    let BuildError::Process(process) = result else {
        panic!("cleanup lost its type")
    };
    assert!(!process.cleanup_complete);
    let diagnostics = String::from_utf8_lossy(&process.stderr);
    assert!(diagnostics.contains("invalid source asset"), "{diagnostics}");
}

use super::*;
use acacia_process_supervisor::{ProcessRunError, ProcessRunErrorKind};
use std::{
    sync::{Arc, atomic::AtomicBool},
    time::Instant,
};

#[test]
fn package_installation_uses_the_original_budget_before_project_access() {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path().join("not-created");
    for canceled in [false, true] {
        let control = PackageControl {
            deadline: Some(Instant::now()),
            cancellation: Some(Arc::new(AtomicBool::new(canceled))),
        };
        let result = install_project_packages(&project, &control).unwrap_err();
        let CliError::Process(process) = result else {
            panic!("lost package budget failure")
        };
        assert_eq!(
            process.kind,
            if canceled {
                ProcessRunErrorKind::Canceled
            } else {
                ProcessRunErrorKind::Deadline
            }
        );
        assert!(process.cleanup_complete);
        assert!(!project.exists());
    }
}

#[test]
fn package_errors_keep_process_kind_output_and_failed_cleanup() {
    let mut process =
        ProcessRunError::cleanup_failure("fetch package", "SSH child retained its pipe");
    process.stdout = b"git progress".to_vec();
    let expected = process.clone();
    let CliError::Process(actual) = pkg_err(PkgError::Process(process)) else {
        panic!("flattened package process error")
    };
    assert_eq!(actual, expected);
}

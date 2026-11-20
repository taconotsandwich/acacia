use super::{apply_cargo_build_settings, explicit_job_arg};
use std::{ffi::OsStr, num::NonZeroUsize, process::Command};

#[test]
fn leaves_user_configured_cargo_jobs_alone() {
    assert_eq!(
        explicit_job_arg(Some(OsStr::new("2")), NonZeroUsize::new(10)),
        None
    );
}

#[test]
fn appends_detected_parallelism_when_jobs_are_not_configured() {
    assert_eq!(
        explicit_job_arg(None, NonZeroUsize::new(10)),
        Some("10".to_string())
    );
}

#[test]
fn skips_jobs_when_parallelism_cannot_be_detected() {
    assert_eq!(explicit_job_arg(None, None), None);
}

#[test]
fn disables_incremental_compilation() {
    let mut command = Command::new("cargo");
    apply_cargo_build_settings(&mut command);
    assert_eq!(
        command
            .get_envs()
            .find(|(key, _)| *key == "CARGO_INCREMENTAL"),
        Some((OsStr::new("CARGO_INCREMENTAL"), Some(OsStr::new("0"))))
    );
}

#[test]
fn overrides_explicit_incremental_compilation() {
    let mut command = Command::new("cargo");
    command.env("CARGO_INCREMENTAL", "1");
    apply_cargo_build_settings(&mut command);
    assert_eq!(
        command
            .get_envs()
            .find(|(key, _)| *key == "CARGO_INCREMENTAL"),
        Some((OsStr::new("CARGO_INCREMENTAL"), Some(OsStr::new("0"))))
    );
}

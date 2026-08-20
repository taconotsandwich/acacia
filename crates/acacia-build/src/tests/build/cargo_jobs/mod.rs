use super::explicit_job_arg;
use std::{ffi::OsStr, num::NonZeroUsize};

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

use std::{ffi::OsStr, num::NonZeroUsize, process::Command};

pub(super) fn append_explicit_jobs(command: &mut Command) {
    let cargo_build_jobs = std::env::var_os("CARGO_BUILD_JOBS");
    let parallelism = std::thread::available_parallelism().ok();
    if let Some(jobs) = explicit_job_arg(cargo_build_jobs.as_deref(), parallelism) {
        command.arg("--jobs").arg(jobs);
    }
}

fn explicit_job_arg(
    cargo_build_jobs: Option<&OsStr>,
    parallelism: Option<NonZeroUsize>,
) -> Option<String> {
    if cargo_build_jobs.is_some() {
        None
    } else {
        parallelism.map(|jobs| jobs.get().to_string())
    }
}

#[cfg(test)]
mod tests {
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
}

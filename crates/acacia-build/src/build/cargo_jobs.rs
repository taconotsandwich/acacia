use std::{ffi::OsStr, num::NonZeroUsize, process::Command};

pub(super) fn apply_cargo_build_settings(command: &mut Command) {
    command.env("CARGO_INCREMENTAL", "0");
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
#[path = "../tests/build/cargo_jobs/mod.rs"]
mod tests;

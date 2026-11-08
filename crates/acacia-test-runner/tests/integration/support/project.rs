use std::{path::PathBuf, time::Duration};

use acacia_test_runner::TestRunner;

pub fn build_timeout() -> Duration {
    std::env::var("ACACIA_TEST_BUILD_TIMEOUT_SECS")
        .map(|value| Duration::from_secs(value.parse().expect("build timeout must be seconds")))
        .unwrap_or(acacia_test_runner::DEFAULT_BUILD_TIMEOUT)
}

pub fn runner() -> TestRunner {
    TestRunner::new(Default::default())
        .with_build_timeout(build_timeout())
        .expect("build timeout must be positive and fit the platform clock")
}

pub struct QualificationDirectory {
    temporary: Option<tempfile::TempDir>,
    pub project: PathBuf,
}

impl QualificationDirectory {
    pub fn new(environment: &str, expected_project_name: &str) -> Self {
        if let Some(path) = std::env::var_os(environment) {
            let project = PathBuf::from(path);
            let manifest = acacia_project::manifest::ProjectManifest::load(&project)
                .expect("reuse an existing qualification project");
            assert_eq!(manifest.project.name, expected_project_name);
            Self {
                temporary: None,
                project,
            }
        } else {
            // A qualification project holds gigabytes of host and player
            // builds, so it lives beside the workspace's own build output
            // rather than in the system temp dir, which can be a small tmpfs.
            let temporary = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR"))
                .expect("create project directory");
            let project = temporary.path().join("project");
            Self {
                temporary: Some(temporary),
                project,
            }
        }
    }
}

impl Drop for QualificationDirectory {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Some(temporary) = self.temporary.take() {
                let _ = temporary.keep();
            }
            eprintln!(
                "Retained failed qualification at {}",
                self.project.display()
            );
        }
    }
}

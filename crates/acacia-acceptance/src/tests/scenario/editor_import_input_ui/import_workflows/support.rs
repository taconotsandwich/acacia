use std::{
    fs,
    ops::Deref,
    path::{Path, PathBuf},
};

use acacia_asset::ImportTarget;
use acacia_core::AssetId;
use acacia_import::{HostPluginRole, ProjectImportService};

pub(super) use crate::scenario::reviewed_imports::PublicationProjection;
use crate::{
    executable_artifact::{ExecutableRole, RequiredExecutableArtifact, lock_test_environment},
    scenario::reviewed_imports::fixture_text,
};

pub(super) struct TestDirectory {
    path: PathBuf,
}

impl TestDirectory {
    pub(super) fn empty(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "acacia-c9-import-{label}-{}-{}",
            std::process::id(),
            AssetId::new()
        ));
        fs::create_dir(&path).expect("create isolated import-test directory");
        Self { path }
    }

    pub(super) fn project(label: &str, packages: &[&str]) -> Self {
        let directory = Self::empty(label);
        fs::create_dir(directory.path.join("assets")).expect("create project asset directory");
        let enabled = packages
            .iter()
            .map(|package| format!("\"{package}\""))
            .collect::<Vec<_>>()
            .join(", ");
        fs::write(
            directory.path.join("acacia.toml"),
            format!(
                "[project]\nname = \"c9-{label}\"\nversion = \"0.1.0\"\n\n\
                 [engine]\nversion = \"0.1.0\"\n\n\
                 [engine.packages]\nenabled = [{enabled}]\n"
            ),
        )
        .expect("write import-test project manifest");
        directory
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    pub(super) fn assets(&self) -> PathBuf {
        self.path.join("assets")
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        if self.path.exists() {
            fs::remove_dir_all(&self.path).unwrap_or_else(|error| {
                panic!(
                    "remove isolated import-test directory {}: {error}",
                    self.path.display()
                )
            });
        }
    }
}

pub(super) struct ReviewedWorkerService {
    service: Option<ProjectImportService>,
    executable: RequiredExecutableArtifact,
    finished: bool,
}

impl ReviewedWorkerService {
    pub(super) fn finish(mut self) {
        drop(self.service.take());
        self.executable
            .validate_unchanged()
            .expect("reviewed import worker must remain byte-for-byte unchanged");
        self.finished = true;
    }
}

impl Deref for ReviewedWorkerService {
    type Target = ProjectImportService;

    fn deref(&self) -> &Self::Target {
        self.service
            .as_ref()
            .expect("reviewed import service must remain open before finish")
    }
}

impl Drop for ReviewedWorkerService {
    fn drop(&mut self) {
        if !self.finished {
            drop(self.service.take());
        }
    }
}

pub(super) fn worker_service(project: &Path) -> ReviewedWorkerService {
    let executable = {
        let _environment = lock_test_environment();
        RequiredExecutableArtifact::from_environment(ExecutableRole::ImportWorker)
    }
    .expect("bind the exact reviewed import worker executable");
    let service = ProjectImportService::open_with_worker(
        project,
        HostPluginRole::Client,
        &ImportTarget::default(),
        executable.canonical_path(),
    )
    .unwrap_or_else(|error| {
        panic!(
            "start exact reviewed import worker {} for {}: {error}",
            executable.canonical_path().display(),
            project.display()
        )
    });
    ReviewedWorkerService {
        service: Some(service),
        executable,
        finished: false,
    }
}

pub(super) fn write_text_fixture(destination: &Path, name: &str) {
    fs::write(
        destination,
        fixture_text(name).expect("known reviewed import fixture"),
    )
    .unwrap_or_else(|error| panic!("write fixture {name} to {}: {error}", destination.display()));
}

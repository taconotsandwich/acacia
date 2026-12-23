//! Where a run writes its results and which contract catalog holds it: the
//! project's `testing` settings. A project can come from anywhere, so each
//! path they name must stay inside the project.

use std::path::{Path, PathBuf};

use acacia_app::{SettingsProvider, SettingsScope, TestingSettings};
use acacia_paths::project_relative::{
    ProjectRelativePathError, existing_project_relative_file, writable_project_relative_file,
};
use acacia_test::{FailureKind, TestFailure};

use crate::TestRunReport;

/// The files and folder a run in one project reads and writes, each inside
/// the project.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct TestOutputs {
    /// The folder each run makes a folder named after its run id in.
    pub(crate) artifact_root: PathBuf,
    pub(crate) contracts: Option<PathBuf>,
    pub(crate) coverage_report: Option<PathBuf>,
    pub(crate) json_report: Option<PathBuf>,
    pub(crate) junit_report: Option<PathBuf>,
}

impl TestOutputs {
    /// What the testing settings of `project` name, or their defaults when
    /// it has none. Nothing is written: reading the settings refuses a path
    /// that is not relative or climbs out with `..`, and a path that leads
    /// out of the project through a link is refused here, before a run
    /// starts.
    pub(crate) fn read(project: &Path) -> Result<Self, TestFailure> {
        let settings = read_settings(project)?;
        let writable = |field: &str, path: &str| {
            writable_project_relative_file(project, path)
                .map(|(_, file)| file)
                .map_err(|error| invalid_path(field, &error))
        };
        let optional = |field: &str, path: Option<&str>| path.map(|path| writable(field, path)).transpose();
        let outputs = Self {
            artifact_root: writable("artifact_root", settings.artifact_root())?,
            contracts: settings
                .contracts()
                .map(|path| {
                    existing_project_relative_file(project, path)
                        .map(|(_, file)| file)
                        .map_err(|error| invalid_path("contracts", &error))
                })
                .transpose()?,
            coverage_report: optional("coverage_report", settings.coverage_report())?,
            json_report: optional("json_report", settings.json_report())?,
            junit_report: optional("junit_report", settings.junit_report())?,
        };
        if outputs.coverage_report.is_some() && outputs.contracts.is_none() {
            return Err(setup(
                "testing setting 'coverage_report' needs a contract catalog in 'contracts'".to_owned(),
            ));
        }
        Ok(outputs)
    }

    /// Save `report` to each report file the settings name, making their
    /// folders as needed.
    pub(crate) fn write_reports(&self, report: &TestRunReport) -> std::io::Result<()> {
        if let Some(path) = &self.json_report {
            make_parent(path)?;
            crate::write_json(report, path)?;
        }
        if let Some(path) = &self.junit_report {
            make_parent(path)?;
            crate::write_junit(report, path)?;
        }
        if let (Some(path), Some(coverage)) = (&self.coverage_report, &report.contract_coverage) {
            make_parent(path)?;
            crate::write_coverage_json(coverage, path)?;
        }
        Ok(())
    }
}

fn make_parent(path: &Path) -> std::io::Result<()> {
    match path.parent() {
        Some(parent) => std::fs::create_dir_all(parent),
        None => Ok(()),
    }
}

fn read_settings(project: &Path) -> Result<TestingSettings, TestFailure> {
    let Some(file) = SettingsScope::Project.file(project, None, TestingSettings::KEY) else {
        return Ok(TestingSettings::default());
    };
    let bytes = match std::fs::read(&file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(TestingSettings::default()),
        Err(error) => return Err(setup(format!("read {}: {error}", file.display()))),
    };
    let table = acacia_app::decode_authored_settings_table(&bytes)
        .map_err(|error| setup(format!("parse {}: {error}", file.display())))?;
    TestingSettings::from_settings_table(&table).map_err(|error| setup(format!("{}: {error}", file.display())))
}

fn invalid_path(field: &str, error: &ProjectRelativePathError) -> TestFailure {
    setup(format!("testing setting '{field}': {error}"))
}

fn setup(message: String) -> TestFailure {
    TestFailure::new(FailureKind::Setup, message)
}

#[cfg(test)]
#[path = "tests/outputs.rs"]
mod tests;

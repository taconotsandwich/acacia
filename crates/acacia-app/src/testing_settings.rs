//! Where a project's test runs keep their results, and which contract
//! catalog holds them: the project-relative paths `acacia test` reads from
//! the project's `testing` settings. Each path must be relative, with no
//! `..`, drive or share in it, or the settings fail to read, so the Project
//! Settings page refuses such a value as it is entered. Links can still
//! lead out of the project, so a tool that writes to a path checks where it
//! resolves first. Only authoring tools read these settings: no plugin
//! group registers them and no build stages them, so a player never has
//! them.

use crate::settings::{
    AuthoringSettingsProvider, SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsSection,
};
use crate::settings::{SettingsError, SettingsProvider};
use acacia_binary::{Table, Value};
use acacia_ecs::Resource;
use acacia_paths::project_relative::normalize_project_relative_path;
use alloc::string::{String, ToString};
use alloc::vec;

/// The folder results go in when the settings name none, inside the
/// project's machine-local folder.
const DEFAULT_ARTIFACT_ROOT: &str = "caches/test-results";

const ARTIFACT_ROOT: &str = "artifact_root";
const CONTRACTS: &str = "contracts";
const COVERAGE_REPORT: &str = "coverage_report";
const JSON_REPORT: &str = "json_report";
const JUNIT_REPORT: &str = "junit_report";

/// The project's testing settings. Each path is relative to the project;
/// an empty optional path is the same as none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestingSettings {
    artifact_root: String,
    contracts: Option<String>,
    coverage_report: Option<String>,
    json_report: Option<String>,
    junit_report: Option<String>,
}

impl Default for TestingSettings {
    fn default() -> Self {
        Self {
            artifact_root: DEFAULT_ARTIFACT_ROOT.to_string(),
            contracts: None,
            coverage_report: None,
            json_report: None,
            junit_report: None,
        }
    }
}

impl TestingSettings {
    /// The folder in which each run makes a folder named after its run id.
    pub fn artifact_root(&self) -> &str {
        &self.artifact_root
    }

    /// The `ValidationCatalog` whose required contracts need passing cases.
    pub fn contracts(&self) -> Option<&str> {
        self.contracts.as_deref()
    }

    /// Where a run also saves its contract coverage; needs [`Self::contracts`].
    pub fn coverage_report(&self) -> Option<&str> {
        self.coverage_report.as_deref()
    }

    /// Where a run also saves its JSON report.
    pub fn json_report(&self) -> Option<&str> {
        self.json_report.as_deref()
    }

    /// Where a run also saves its JUnit XML report.
    pub fn junit_report(&self) -> Option<&str> {
        self.junit_report.as_deref()
    }
}

impl Resource for TestingSettings {}

impl SettingsProvider for TestingSettings {
    const KEY: &'static str = "testing";
    const TYPE_NAME: Option<&'static str> = None;

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        let defaults = Self::default();
        Ok(Self {
            artifact_root: path(table, ARTIFACT_ROOT)?.unwrap_or(defaults.artifact_root),
            contracts: optional_path(table, CONTRACTS)?,
            coverage_report: optional_path(table, COVERAGE_REPORT)?,
            json_report: optional_path(table, JSON_REPORT)?,
            junit_report: optional_path(table, JUNIT_REPORT)?,
        })
    }
}

/// The path `field` names as written, refused unless it is relative and
/// stays inside the folder it is joined to.
fn path(table: &Table, field: &str) -> Result<Option<String>, SettingsError> {
    let invalid = |message: String| SettingsError::InvalidValue {
        field: field.to_string(),
        message,
    };
    match table.get(field) {
        None => Ok(None),
        Some(Value::String(path)) => {
            normalize_project_relative_path(path).map_err(|error| invalid(error.to_string()))?;
            Ok(Some(path.to_string()))
        }
        Some(_) => Err(invalid("expected a path relative to the project".to_string())),
    }
}

fn optional_path(table: &Table, field: &str) -> Result<Option<String>, SettingsError> {
    match table.get(field) {
        Some(Value::String(path)) if path.trim().is_empty() => Ok(None),
        _ => path(table, field),
    }
}

impl AuthoringSettingsProvider for TestingSettings {
    const DISPLAY_NAME: &'static str = "Testing";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        let mut table = Table::new();
        let optional = |path: &Option<String>| Value::String(path.clone().unwrap_or_default());
        table.insert(ARTIFACT_ROOT.to_string(), Value::String(self.artifact_root.clone()));
        table.insert(CONTRACTS.to_string(), optional(&self.contracts));
        table.insert(COVERAGE_REPORT.to_string(), optional(&self.coverage_report));
        table.insert(JSON_REPORT.to_string(), optional(&self.json_report));
        table.insert(JUNIT_REPORT.to_string(), optional(&self.junit_report));
        Ok(table)
    }

    fn schema() -> SettingsSchema {
        let field = |key: &str, label: &str, tooltip: &str| SettingsFieldDef {
            key: key.to_string(),
            label: label.to_string(),
            field_type: SettingsFieldType::String,
            tooltip: Some(tooltip.to_string()),
            range: None,
            variants: None,
        };
        SettingsSchema {
            sections: vec![
                SettingsSection {
                    title: "Results".to_string(),
                    fields: vec![
                        field(
                            ARTIFACT_ROOT,
                            "Artifact Root",
                            "Project folder in which each test run keeps its evidence and results.json, \
                             in a folder named after the run",
                        ),
                        field(
                            JSON_REPORT,
                            "JSON Report",
                            "Project file a test run also saves its JSON report to; empty for none",
                        ),
                        field(
                            JUNIT_REPORT,
                            "JUnit Report",
                            "Project file a test run also saves its JUnit XML report to; empty for none",
                        ),
                    ],
                },
                SettingsSection {
                    title: "Contracts".to_string(),
                    fields: vec![
                        field(
                            CONTRACTS,
                            "Contract Catalog",
                            "ValidationCatalog JSON file in the project whose required contracts need \
                             passing Covers cases; empty for none",
                        ),
                        field(
                            COVERAGE_REPORT,
                            "Coverage Report",
                            "Project file a test run also saves its contract coverage to; needs a contract \
                             catalog; empty for none",
                        ),
                    ],
                },
            ],
        }
    }
}

#[cfg(test)]
#[path = "tests/testing_settings.rs"]
mod tests;

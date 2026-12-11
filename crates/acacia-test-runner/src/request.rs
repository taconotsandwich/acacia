use crate::{TestRuntime, TestTarget};
use acacia_test::{TestDescriptor, TestGpuAdapter, TestHost, TestPresentation};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Which project test suites `acacia test list|run` includes.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TestSuite {
    /// Both Cargo script tests and engine `#[acacia_test]` / `[AcaciaTest]` suites.
    #[default]
    All,
    /// Only Cargo `#[test]` suites in the project's declared Rust script crates.
    Cargo,
    /// Only engine `#[acacia_test]` / `[AcaciaTest]` suites.
    Engine,
}

impl TestSuite {
    pub const fn includes_cargo(self) -> bool {
        matches!(self, Self::All | Self::Cargo)
    }

    pub const fn includes_engine(self) -> bool {
        matches!(self, Self::All | Self::Engine)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TestRunRequest {
    pub project: PathBuf,
    #[serde(default)]
    pub suite: TestSuite,
    #[serde(default)]
    pub filter: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub ids: Vec<String>,
    #[serde(default)]
    pub host: Option<TestHost>,
    #[serde(default)]
    pub target: TestTarget,
    #[serde(default)]
    pub runtime: TestRuntime,
    #[serde(default)]
    pub device: Option<String>,
    /// Grant microphone access to the dedicated mobile test app after each install.
    #[serde(default)]
    pub grant_microphone: bool,
    #[serde(default)]
    pub presentation: Option<TestPresentation>,
    #[serde(default)]
    pub gpu_adapter: Option<TestGpuAdapter>,
    #[serde(default)]
    pub artifact_root: Option<PathBuf>,
    #[serde(default)]
    pub contracts: Option<PathBuf>,
    #[serde(default)]
    pub update_baselines: bool,
}

impl TestRunRequest {
    pub fn new(project: impl Into<PathBuf>) -> Self {
        Self {
            project: project.into(),
            suite: TestSuite::All,
            filter: None,
            tags: Vec::new(),
            ids: Vec::new(),
            host: None,
            target: TestTarget::Native,
            runtime: TestRuntime::Default,
            device: None,
            grant_microphone: false,
            presentation: None,
            gpu_adapter: None,
            artifact_root: None,
            contracts: None,
            update_baselines: false,
        }
    }

    pub fn matches(&self, test: &TestDescriptor) -> bool {
        self.filter
            .as_ref()
            .is_none_or(|filter| test.id.contains(filter) || test.name.contains(filter))
            && self.tags.iter().all(|tag| test.options.tags.contains(tag))
            && (self.ids.is_empty() || self.ids.contains(&test.id))
    }
}

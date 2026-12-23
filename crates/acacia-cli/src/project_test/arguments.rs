//! The arguments of the test routes, and the command line's flags that become them.

use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use acacia_test::{TestGpuAdapter, TestHost, TestPresentation};
use acacia_test_runner::{
    DEFAULT_BUILD_TIMEOUT, EnvOverrides, TestRunRequest, TestRunner, TestRuntime, TestSuite, TestTarget,
};
use serde::{Deserialize, Serialize};

use super::{ListArgs, OutputFormat, RunArgs, Selection};
use crate::error::CliError;

/// The arguments of the test list and test run routes; the list route takes
/// the selection and the format only.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct TestArguments {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build_timeout_secs: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suite: Option<TestSuite>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<TestHost>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<TestTarget>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub managed_runtime: Option<TestRuntime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grant_microphone: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub presentation: Option<TestPresentation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_adapter: Option<TestGpuAdapter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artifact_root: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contracts: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coverage_report: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub json_report: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub junit_report: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_baselines: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<OutputFormat>,
}

impl TestArguments {
    /// A runner that builds project images within this call's budget.
    pub(super) fn runner(&self) -> Result<TestRunner, CliError> {
        let timeout = self
            .build_timeout_secs
            .map_or(DEFAULT_BUILD_TIMEOUT, Duration::from_secs);
        let overrides = EnvOverrides::read(|name| std::env::var_os(name));
        Ok(TestRunner::new(overrides).with_build_timeout(timeout)?)
    }

    pub(super) fn request(&self, project: &Path) -> TestRunRequest {
        TestRunRequest {
            suite: self.suite.unwrap_or(TestSuite::All),
            filter: self.filter.clone(),
            tags: self.tags.clone(),
            ids: self.ids.clone(),
            host: self.host,
            target: self.target.unwrap_or_default(),
            runtime: self.managed_runtime.unwrap_or_default(),
            device: self.device.clone(),
            grant_microphone: self.grant_microphone.unwrap_or_default(),
            presentation: self.presentation,
            gpu_adapter: self.gpu_adapter,
            artifact_root: self.artifact_root.clone(),
            contracts: self.contracts.clone(),
            update_baselines: self.update_baselines.unwrap_or_default(),
            ..TestRunRequest::new(project)
        }
    }

    /// These arguments for an editor. It finds every path from any working
    /// directory, and prints nothing: a format would print to its Console.
    pub(super) fn for_editor(&self) -> io::Result<Self> {
        let absolute = |path: &Option<PathBuf>| path.as_ref().map(std::path::absolute).transpose();
        Ok(Self {
            artifact_root: absolute(&self.artifact_root)?,
            contracts: absolute(&self.contracts)?,
            coverage_report: absolute(&self.coverage_report)?,
            json_report: absolute(&self.json_report)?,
            junit_report: absolute(&self.junit_report)?,
            format: None,
            ..self.clone()
        })
    }

    /// What the call prints as it goes: standard output when it names a format,
    /// and nothing otherwise.
    pub(super) fn output(&self) -> (OutputFormat, Box<dyn Write>) {
        match self.format {
            Some(format) => (format, Box::new(io::stdout())),
            None => (OutputFormat::Human, Box::new(io::sink())),
        }
    }
}

impl Selection {
    fn arguments(&self, format: OutputFormat) -> TestArguments {
        TestArguments {
            build_timeout_secs: Some(self.build_timeout_secs),
            suite: self.suite,
            filter: self.filter.clone(),
            tags: self.tags.clone(),
            ids: self.ids.clone(),
            format: Some(format),
            ..TestArguments::default()
        }
    }
}

impl ListArgs {
    pub(super) fn arguments(&self) -> TestArguments {
        self.selection.arguments(self.format)
    }
}

impl RunArgs {
    pub(super) fn arguments(&self) -> TestArguments {
        TestArguments {
            host: self.host,
            target: Some(self.target),
            managed_runtime: Some(self.runtime),
            device: self.device.clone(),
            grant_microphone: Some(self.grant_microphone),
            presentation: self.presentation,
            gpu_adapter: self.gpu_adapter,
            artifact_root: self.artifact_root.clone(),
            contracts: self.contracts.clone(),
            coverage_report: self.coverage_report.clone(),
            json_report: self.json_report.clone(),
            junit_report: self.junit_report.clone(),
            update_baselines: Some(self.update_baselines),
            ..self.selection.arguments(self.format)
        }
    }
}

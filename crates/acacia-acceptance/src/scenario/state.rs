use std::{fmt, path::Path};

use crate::fixture::ConstructedWorkspace;
use crate::{FixtureWorkspace, ScenarioAdapterResources};

use super::adapters::{
    AssetServerAdapter, CargoProcessAdapter, CliProcessAdapter, EditorUiAdapter,
    GpuReadbackAdapter, ImportProcessAdapter, InputFrameAdapter, InstalledAdapterRegistry,
    LoopbackAdapter, ManagedCoreclrAdapter, NavigationQueryAdapter, PersistenceStoreAdapter,
    PlatformBuildAdapter, RuntimePlayAdapter, SemanticUiAdapter,
};
#[cfg(unix)]
use super::adapters::{EditorNdjsonProcessAdapter, EditorSessionAdapter};
use super::evidence::ScenarioEvidenceDraft;
use super::native_worker_fixture::NativeWorkerFixture;
use super::plan::ScenarioPlan;
use super::processes::ScenarioProcessRegistry;

#[derive(Debug)]
pub(super) enum ScenarioWorkspace {
    Fixture(FixtureWorkspace),
    Constructed(ConstructedWorkspace),
}

impl ScenarioWorkspace {
    pub(super) fn working_root(&self) -> &Path {
        match self {
            Self::Fixture(workspace) => workspace.working_root(),
            Self::Constructed(workspace) => workspace.working_root(),
        }
    }

    pub(super) fn scenario_root(&self) -> &Path {
        match self {
            Self::Fixture(workspace) => workspace.scenario_root(),
            Self::Constructed(workspace) => workspace.scenario_root(),
        }
    }

    pub(super) fn fixture(&self) -> Option<&FixtureWorkspace> {
        match self {
            Self::Fixture(workspace) => Some(workspace),
            Self::Constructed(_) => None,
        }
    }

    pub(super) fn resource_name(&self) -> &'static str {
        match self {
            Self::Fixture(_) => "fixture-workspace",
            Self::Constructed(_) => "constructed-workspace",
        }
    }

    pub(super) fn remove(self) -> Result<(), crate::FixtureIsolationError> {
        match self {
            Self::Fixture(workspace) => workspace.remove(),
            Self::Constructed(workspace) => workspace.remove(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScenarioTeardownPhase {
    ExitPlay,
    TerminateProcessTrees,
    ReapProcesses,
    CloseAdapters,
    RemoveWorkspace,
}

impl ScenarioTeardownPhase {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ExitPlay => "exit-play",
            Self::TerminateProcessTrees => "terminate-process-trees",
            Self::ReapProcesses => "reap-processes",
            Self::CloseAdapters => "close-adapters",
            Self::RemoveWorkspace => "remove-workspace",
        }
    }
}

impl fmt::Display for ScenarioTeardownPhase {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioTeardownFailure {
    pub phase: ScenarioTeardownPhase,
    pub resource: String,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioTeardownObservation {
    pub phase: ScenarioTeardownPhase,
    pub resource: String,
    pub detail: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioTeardownPhaseReport {
    pub phase: ScenarioTeardownPhase,
    pub observations: Vec<ScenarioTeardownObservation>,
    pub failures: Vec<ScenarioTeardownFailure>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioTeardownReport {
    phases: Vec<ScenarioTeardownPhaseReport>,
}

impl ScenarioTeardownReport {
    pub(super) fn new() -> Self {
        Self {
            phases: Vec::with_capacity(5),
        }
    }

    pub(super) fn push(&mut self, phase: ScenarioTeardownPhase, cleanup: ResourceCleanupReport) {
        self.phases.push(ScenarioTeardownPhaseReport {
            phase,
            observations: cleanup
                .observations
                .into_iter()
                .map(|observation| ScenarioTeardownObservation {
                    phase,
                    resource: observation.resource,
                    detail: observation.detail,
                })
                .collect(),
            failures: cleanup
                .failures
                .into_iter()
                .map(|failure| ScenarioTeardownFailure {
                    phase,
                    resource: failure.resource,
                    message: failure.message,
                })
                .collect(),
        });
    }

    #[cfg(test)]
    pub(crate) fn successful_for_test() -> Self {
        let mut report = Self::new();
        for phase in [
            ScenarioTeardownPhase::ExitPlay,
            ScenarioTeardownPhase::TerminateProcessTrees,
            ScenarioTeardownPhase::ReapProcesses,
            ScenarioTeardownPhase::CloseAdapters,
            ScenarioTeardownPhase::RemoveWorkspace,
        ] {
            report.push(phase, ResourceCleanupReport::default());
        }
        report
    }

    #[cfg(test)]
    pub(crate) fn failed_for_test(
        failed_phase: ScenarioTeardownPhase,
        resource: &str,
        message: &str,
    ) -> Self {
        let mut report = Self::new();
        for phase in [
            ScenarioTeardownPhase::ExitPlay,
            ScenarioTeardownPhase::TerminateProcessTrees,
            ScenarioTeardownPhase::ReapProcesses,
            ScenarioTeardownPhase::CloseAdapters,
            ScenarioTeardownPhase::RemoveWorkspace,
        ] {
            let cleanup = if phase == failed_phase {
                ResourceCleanupReport::failure(resource, message)
            } else {
                ResourceCleanupReport::default()
            };
            report.push(phase, cleanup);
        }
        report
    }

    #[must_use]
    pub fn phases(&self) -> &[ScenarioTeardownPhaseReport] {
        &self.phases
    }

    pub fn failures(&self) -> impl Iterator<Item = &ScenarioTeardownFailure> {
        self.phases.iter().flat_map(|phase| phase.failures.iter())
    }

    #[must_use]
    pub fn is_success(&self) -> bool {
        self.failures().next().is_none()
    }
}

impl fmt::Display for ScenarioTeardownReport {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_success() {
            return formatter.write_str("all teardown phases completed");
        }
        let failures = self
            .failures()
            .map(|failure| {
                format!(
                    "{} `{}`: {}",
                    failure.phase, failure.resource, failure.message
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        formatter.write_str(&failures)
    }
}

#[derive(Debug)]
pub(super) struct ResourceCleanupFailure {
    pub(super) resource: String,
    pub(super) message: String,
}

#[derive(Debug)]
pub(super) struct ResourceCleanupObservation {
    pub(super) resource: String,
    pub(super) detail: String,
}

#[derive(Debug, Default)]
pub(super) struct ResourceCleanupReport {
    pub(super) observations: Vec<ResourceCleanupObservation>,
    pub(super) failures: Vec<ResourceCleanupFailure>,
}

impl ResourceCleanupReport {
    pub(super) fn success(resource: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            observations: vec![ResourceCleanupObservation {
                resource: resource.into(),
                detail: detail.into(),
            }],
            failures: Vec::new(),
        }
    }

    pub(super) fn failure(resource: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            observations: Vec::new(),
            failures: vec![ResourceCleanupFailure {
                resource: resource.into(),
                message: message.into(),
            }],
        }
    }
}

/// All resources and cleanup evidence owned by one Cucumber scenario.
#[derive(Debug, Default)]
pub struct ScenarioScope {
    pub(super) plan: Option<ScenarioPlan>,
    pub(super) evidence: Option<ScenarioEvidenceDraft>,
    pub(super) runtime_play: Option<RuntimePlayAdapter>,
    pub(super) asset_server: Option<AssetServerAdapter>,
    pub(super) cargo_process: Option<CargoProcessAdapter>,
    pub(super) cli_process: Option<CliProcessAdapter>,
    pub(super) editor_ui: Option<EditorUiAdapter>,
    #[cfg(unix)]
    pub(super) editor_ndjson_process: Option<EditorNdjsonProcessAdapter>,
    #[cfg(unix)]
    pub(super) editor_session: Option<EditorSessionAdapter>,
    pub(super) gpu_readback: Option<GpuReadbackAdapter>,
    pub(super) import_process: Option<ImportProcessAdapter>,
    pub(super) input_frame: Option<InputFrameAdapter>,
    pub(super) loopback: Option<LoopbackAdapter>,
    pub(super) managed_coreclr: Option<ManagedCoreclrAdapter>,
    pub(super) navigation_query: Option<NavigationQueryAdapter>,
    pub(super) persistence_store: Option<PersistenceStoreAdapter>,
    pub(super) platform_build: Option<PlatformBuildAdapter>,
    pub(super) semantic_ui: Option<SemanticUiAdapter>,
    pub(super) native_worker_fixture: Option<NativeWorkerFixture>,
    pub(super) installed_adapters: InstalledAdapterRegistry,
    pub(super) workspace: Option<ScenarioWorkspace>,
    pub(super) processes: ScenarioProcessRegistry,
    pub(super) cleanup_resources: ScenarioAdapterResources,
    pub(super) teardown_report: Option<ScenarioTeardownReport>,
    pub(super) completion_attempted: bool,
}

impl ScenarioScope {
    fn emergency_cleanup(&mut self) {
        if let Some(runtime_play) = self.runtime_play.as_mut() {
            let _ = runtime_play.exit();
        }
        let processes_reaped = self.processes.emergency_cleanup();
        self.cleanup_resources.emergency_close();
        if let Some(workspace) = self.workspace.take() {
            if processes_reaped && self.cleanup_resources.all_closed() {
                let _ = workspace.remove();
            } else {
                std::mem::forget(workspace);
            }
        }
    }
}

impl Drop for ScenarioScope {
    fn drop(&mut self) {
        self.emergency_cleanup();
    }
}

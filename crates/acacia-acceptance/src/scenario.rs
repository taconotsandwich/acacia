mod adapters;
mod processes;
#[cfg(test)]
mod tests;

use std::{fmt, rc::Rc};

use acacia_editor_play::PlayModeBackend;
use acacia_editor_runtime::RuntimePlayBackend;

use crate::{
    FixtureIdentity, FixtureSourceKind, FixtureWorkspace, GherkinScenarioId, ScenarioMetadata,
};

pub use adapters::ScenarioAdapterResources;
pub use processes::{ScenarioProcessId, ScenarioProcessRegistry};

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
    fn new() -> Self {
        Self {
            phases: Vec::with_capacity(5),
        }
    }

    fn push(&mut self, phase: ScenarioTeardownPhase, cleanup: ResourceCleanupReport) {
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

#[derive(Clone, Debug)]
pub struct ScenarioPlan {
    metadata: ScenarioMetadata,
    fixture: FixtureIdentity,
    evidence_sink: ScenarioTeardownSink,
}

impl ScenarioPlan {
    pub(crate) fn new(
        metadata: ScenarioMetadata,
        fixture: FixtureIdentity,
        evidence_sink: ScenarioTeardownSink,
    ) -> Self {
        Self {
            metadata,
            fixture,
            evidence_sink,
        }
    }

    #[must_use]
    pub const fn scenario_id(&self) -> &GherkinScenarioId {
        &self.metadata.scenario_id
    }

    #[must_use]
    pub const fn metadata(&self) -> &ScenarioMetadata {
        &self.metadata
    }

    #[must_use]
    pub const fn fixture(&self) -> &FixtureIdentity {
        &self.fixture
    }
}

type TeardownRecorder = dyn Fn(&GherkinScenarioId, ScenarioTeardownReport) -> Result<(), String>;

#[derive(Clone)]
pub struct ScenarioTeardownSink {
    recorder: Rc<TeardownRecorder>,
}

impl ScenarioTeardownSink {
    pub(crate) fn from_recorder(
        recorder: impl Fn(&GherkinScenarioId, ScenarioTeardownReport) -> Result<(), String> + 'static,
    ) -> Self {
        Self {
            recorder: Rc::new(recorder),
        }
    }

    fn record(
        &self,
        scenario_id: &GherkinScenarioId,
        report: ScenarioTeardownReport,
    ) -> Result<(), String> {
        (self.recorder)(scenario_id, report)
    }
}

impl fmt::Debug for ScenarioTeardownSink {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ScenarioTeardownSink")
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
struct ResourceCleanupFailure {
    resource: String,
    message: String,
}

#[derive(Debug)]
struct ResourceCleanupObservation {
    resource: String,
    detail: String,
}

#[derive(Debug, Default)]
struct ResourceCleanupReport {
    observations: Vec<ResourceCleanupObservation>,
    failures: Vec<ResourceCleanupFailure>,
}

impl ResourceCleanupReport {
    fn success(resource: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            observations: vec![ResourceCleanupObservation {
                resource: resource.into(),
                detail: detail.into(),
            }],
            failures: Vec::new(),
        }
    }

    fn failure(resource: impl Into<String>, message: impl Into<String>) -> Self {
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
    plan: Option<ScenarioPlan>,
    backend: RuntimePlayBackend,
    fixture: Option<FixtureWorkspace>,
    processes: ScenarioProcessRegistry,
    adapters: ScenarioAdapterResources,
    teardown_report: Option<ScenarioTeardownReport>,
    teardown_recorded: bool,
}

impl ScenarioScope {
    pub fn install(&mut self, plan: ScenarioPlan) -> Result<(), String> {
        if self.plan.is_some() {
            return Err("scenario scope was installed more than once".to_owned());
        }
        if self.teardown_report.is_some() {
            return Err("scenario scope cannot be installed after teardown".to_owned());
        }
        self.plan = Some(plan);
        Ok(())
    }

    #[must_use]
    pub fn plan(&self) -> &ScenarioPlan {
        self.plan
            .as_ref()
            .expect("scenario plan must be installed by the before hook")
    }

    pub fn fixture_identity(
        &self,
        source_kind: FixtureSourceKind,
        name: &str,
    ) -> Result<&FixtureIdentity, String> {
        let fixture = self.plan().fixture();
        if fixture.source_kind != source_kind || fixture.name != name {
            return Err(format!(
                "scenario `{}` is bound to {} fixture `{}` rather than {} fixture `{name}`",
                self.plan().scenario_id(),
                fixture.source_kind.as_str(),
                fixture.name,
                source_kind.as_str()
            ));
        }
        Ok(fixture)
    }

    pub fn install_fixture(&mut self, fixture: FixtureWorkspace) -> Result<(), String> {
        if self.fixture.is_some() {
            return Err("a scenario may isolate exactly one fixture workspace".to_owned());
        }
        if self.teardown_report.is_some() {
            return Err("a fixture workspace cannot be installed after teardown".to_owned());
        }
        self.fixture = Some(fixture);
        Ok(())
    }

    #[must_use]
    pub const fn fixture(&self) -> Option<&FixtureWorkspace> {
        self.fixture.as_ref()
    }

    #[must_use]
    pub const fn backend(&self) -> &RuntimePlayBackend {
        &self.backend
    }

    pub const fn backend_mut(&mut self) -> &mut RuntimePlayBackend {
        &mut self.backend
    }

    pub const fn processes_mut(&mut self) -> &mut ScenarioProcessRegistry {
        &mut self.processes
    }

    pub const fn adapters_mut(&mut self) -> &mut ScenarioAdapterResources {
        &mut self.adapters
    }

    pub fn teardown(&mut self) -> Result<ScenarioTeardownReport, String> {
        if let Some(report) = self.teardown_report.clone() {
            self.record_teardown_if_needed(&report)?;
            return Ok(report);
        }
        let mut report = ScenarioTeardownReport::new();
        let exit =
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.backend.exit())) {
                Ok(Ok(())) => ResourceCleanupReport::success("runtime-play", "exit completed"),
                Ok(Err(error)) => ResourceCleanupReport::failure("runtime-play", error.to_string()),
                Err(payload) => ResourceCleanupReport::failure(
                    "runtime-play",
                    format!("exit panicked: {}", panic_payload(payload)),
                ),
            };
        report.push(ScenarioTeardownPhase::ExitPlay, exit);
        report.push(
            ScenarioTeardownPhase::TerminateProcessTrees,
            self.processes.terminate_all(),
        );
        report.push(
            ScenarioTeardownPhase::ReapProcesses,
            self.processes.reap_all(),
        );
        report.push(
            ScenarioTeardownPhase::CloseAdapters,
            self.adapters.close_all(),
        );
        let workspace = if self.processes.all_reaped() {
            match self.fixture.take() {
                Some(fixture) => {
                    let root = fixture.scenario_root().display().to_string();
                    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        fixture.remove()
                    })) {
                        Ok(Ok(())) => ResourceCleanupReport::success(
                            "fixture-workspace",
                            format!("removed {root}"),
                        ),
                        Ok(Err(error)) => {
                            ResourceCleanupReport::failure("fixture-workspace", error.to_string())
                        }
                        Err(payload) => ResourceCleanupReport::failure(
                            "fixture-workspace",
                            format!("removal panicked: {}", panic_payload(payload)),
                        ),
                    }
                }
                None => ResourceCleanupReport::success(
                    "fixture-workspace",
                    "no workspace was installed",
                ),
            }
        } else {
            ResourceCleanupReport::failure(
                "fixture-workspace",
                "workspace removal is blocked until every process tree is reaped",
            )
        };
        report.push(ScenarioTeardownPhase::RemoveWorkspace, workspace);
        self.teardown_report = Some(report.clone());
        self.record_teardown_if_needed(&report)?;
        Ok(report)
    }

    fn record_teardown_if_needed(&mut self, report: &ScenarioTeardownReport) -> Result<(), String> {
        if self.teardown_recorded {
            return Ok(());
        }
        let plan = self
            .plan
            .as_ref()
            .ok_or_else(|| "scenario teardown has no installed scenario plan".to_owned())?;
        plan.evidence_sink
            .record(plan.scenario_id(), report.clone())?;
        self.teardown_recorded = true;
        Ok(())
    }

    #[must_use]
    pub const fn teardown_report(&self) -> Option<&ScenarioTeardownReport> {
        self.teardown_report.as_ref()
    }

    fn emergency_cleanup(&mut self) {
        let _ = self.backend.exit();
        let processes_reaped = self.processes.emergency_cleanup();
        self.adapters.emergency_close();
        if let Some(fixture) = self.fixture.take() {
            if processes_reaped {
                let _ = fixture.remove();
            } else {
                std::mem::forget(fixture);
            }
        }
    }
}

fn panic_payload(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "non-string panic payload".to_owned()
    }
}

impl Drop for ScenarioScope {
    fn drop(&mut self) {
        self.emergency_cleanup();
    }
}

mod adapters;
mod containment;
mod evidence;
mod native_ffi_fixture;
mod oracles;
mod panic_support;
mod plan;
mod process_observation;
mod processes;
mod reviewed_assets;
mod reviewed_cli;
mod reviewed_editor;
mod reviewed_gpu;
mod reviewed_hierarchy;
mod reviewed_imports;
mod reviewed_input;
mod reviewed_loopback;
mod reviewed_managed;
mod reviewed_native_scripts;
mod reviewed_navigation;
mod reviewed_persistence;
mod reviewed_platform_build;
mod reviewed_platform_runtime;
mod reviewed_runtime;
mod reviewed_semantic_ui;
mod reviewed_unroutable_script;
#[cfg(test)]
mod tests;

use std::{fmt, path::Path};

use acacia_validation::{MutationOutcome, NegativeControlId};

use crate::fixture::ConstructedWorkspace;
use crate::{
    FixtureIdentity, FixtureSourceKind, FixtureWorkspace, NegativeControlEvidence,
    ObservedObservation, ScenarioAdapter, ScenarioArtifact, ScenarioArtifactSet, ScenarioFailure,
    ScenarioSkip,
};
#[cfg(test)]
use crate::{GherkinScenarioId, ScenarioExecutionId, ScenarioMetadata};

pub(crate) use adapters::fixed_timestep_seconds;
use adapters::InstalledAdapterRegistry;
pub(in crate::scenario) use adapters::{
    prepare_command_environment, set_controlled_command_path, system_command_directories,
};
pub use adapters::{
    AssetServerAdapter, CliProcessAdapter, EditorUiAdapter, GpuReadbackAdapter, HeadlessCanvas,
    ImportProcessAdapter, InputFrameAdapter, InstalledAdapterReport, InstalledClockControl,
    InstalledRandomnessControl, LoopbackAdapter, LoopbackCloseStep, LoopbackReplicationSession,
    LoopbackSetupTransition, ManagedCoreclrAdapter, NavigationQueryAdapter,
    PersistenceStoreAdapter, PlatformBuildAdapter, RuntimePlayAdapter, ScenarioAdapterResources,
    SemanticUiAdapter, TargetDeviceConfiguration,
};
#[cfg(unix)]
pub use adapters::{EditorNdjsonProcessAdapter, EditorSessionAdapter};
pub(crate) use evidence::ScenarioCompletionDraft;
use evidence::ScenarioEvidenceDraft;
pub use oracles::{
    project_complete_node_file, project_named_3d_node, project_world_roots,
    qualify_malformed_packet_counter_atomicity, qualify_one_pump_replication,
    qualify_quadrant_readback, qualify_resize_readback, AppliedComponentRemovalProjection,
    AppliedReplicationEntryProjection, AppliedReplicationMessageProjection,
    ExpectedOnePumpReplication, MalformedPacketCounterObservation, NetworkHealthProjection,
    NetworkOracleError, NetworkStateProjection, OnePumpReplicationObservation,
    QuadrantReadbackObservation, ResizeReadbackObservation, Rgba8ReadbackProjection,
    RuntimeNode3dProjection, RuntimeNodeFileProjection, RuntimeRootNodeProjection,
    RuntimeTransform3dProjection, RuntimeWorldRootsProjection,
};
pub(crate) use panic_support::panic_payload;
pub use plan::{ScenarioCompletionSink, ScenarioPlan};
pub(in crate::scenario) use process_observation::read_bounded_regular_file;
pub use processes::{ScenarioProcessId, ScenarioProcessRegistry};
pub use reviewed_assets::ReviewedAssetAssertion;
pub(crate) use reviewed_assets::ReviewedAssetDriver;
pub use reviewed_cli::ReviewedCliAssertion;
pub(crate) use reviewed_cli::ReviewedCliDriver;
pub use reviewed_editor::ReviewedEditorAssertion;
pub(crate) use reviewed_editor::ReviewedEditorDriver;
pub use reviewed_gpu::ReviewedGpuAssertion;
pub(crate) use reviewed_gpu::ReviewedGpuDriver;
pub use reviewed_hierarchy::ReviewedHierarchyAssertion;
pub(crate) use reviewed_hierarchy::ReviewedHierarchyDriver;
pub use reviewed_imports::ReviewedImportAssertion;
pub(crate) use reviewed_imports::ReviewedImportDriver;
pub(crate) use reviewed_input::ReviewedInputDriver;
pub use reviewed_input::{ReviewedInputAction, ReviewedInputAssertion, ReviewedInputGiven};
pub use reviewed_loopback::ReviewedLoopbackAssertion;
pub(crate) use reviewed_loopback::ReviewedLoopbackDriver;
pub use reviewed_managed::ReviewedManagedAssertion;
pub(crate) use reviewed_managed::ReviewedManagedDriver;
pub use reviewed_native_scripts::ReviewedNativeScriptAssertion;
pub(crate) use reviewed_native_scripts::ReviewedNativeScriptDriver;
pub use reviewed_navigation::ReviewedNavigationAssertion;
pub(crate) use reviewed_navigation::ReviewedNavigationDriver;
pub(crate) use reviewed_persistence::ReviewedPersistenceDriver;
pub use reviewed_persistence::{
    ReviewedPersistenceAction, ReviewedPersistenceAssertion, ReviewedPersistenceGiven,
};
pub use reviewed_platform_build::ReviewedPlatformBuildAssertion;
pub(crate) use reviewed_platform_build::ReviewedPlatformBuildDriver;
pub(crate) use reviewed_platform_runtime::ReviewedPlatformRuntimeDriver;
pub use reviewed_platform_runtime::{
    ReviewedPlatformRuntimeAssertion, TARGET_RUNTIME_EXECUTABLE_PATH_ENV,
    TARGET_RUNTIME_PACKAGE_PATH_ENV,
};
pub use reviewed_runtime::ReviewedRuntimeAssertion;
pub(crate) use reviewed_runtime::ReviewedRuntimeDriver;
pub(crate) use reviewed_semantic_ui::ReviewedSemanticUiDriver;
pub use reviewed_semantic_ui::{
    ReviewedSemanticUiDispatch, ReviewedSemanticUiExclusion, ReviewedSemanticUiInput,
    ReviewedSemanticUiSetup,
};
pub use reviewed_unroutable_script::ReviewedUnroutableAssertion;
pub(crate) use reviewed_unroutable_script::ReviewedUnroutableDriver;

#[derive(Debug)]
enum ScenarioWorkspace {
    Fixture(FixtureWorkspace),
    Constructed(ConstructedWorkspace),
}

impl ScenarioWorkspace {
    fn working_root(&self) -> &Path {
        match self {
            Self::Fixture(workspace) => workspace.working_root(),
            Self::Constructed(workspace) => workspace.working_root(),
        }
    }

    fn scenario_root(&self) -> &Path {
        match self {
            Self::Fixture(workspace) => workspace.scenario_root(),
            Self::Constructed(workspace) => workspace.scenario_root(),
        }
    }

    fn fixture(&self) -> Option<&FixtureWorkspace> {
        match self {
            Self::Fixture(workspace) => Some(workspace),
            Self::Constructed(_) => None,
        }
    }

    fn resource_name(&self) -> &'static str {
        match self {
            Self::Fixture(_) => "fixture-workspace",
            Self::Constructed(_) => "constructed-workspace",
        }
    }

    fn remove(self) -> Result<(), crate::FixtureIsolationError> {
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
    evidence: Option<ScenarioEvidenceDraft>,
    runtime_play: Option<RuntimePlayAdapter>,
    asset_server: Option<AssetServerAdapter>,
    cli_process: Option<CliProcessAdapter>,
    editor_ui: Option<EditorUiAdapter>,
    #[cfg(unix)]
    editor_ndjson_process: Option<EditorNdjsonProcessAdapter>,
    #[cfg(unix)]
    editor_session: Option<EditorSessionAdapter>,
    gpu_readback: Option<GpuReadbackAdapter>,
    import_process: Option<ImportProcessAdapter>,
    input_frame: Option<InputFrameAdapter>,
    loopback: Option<LoopbackAdapter>,
    managed_coreclr: Option<ManagedCoreclrAdapter>,
    navigation_query: Option<NavigationQueryAdapter>,
    persistence_store: Option<PersistenceStoreAdapter>,
    platform_build: Option<PlatformBuildAdapter>,
    semantic_ui: Option<SemanticUiAdapter>,
    native_ffi_fixture: Option<native_ffi_fixture::NativeFfiFixture>,
    installed_adapters: InstalledAdapterRegistry,
    workspace: Option<ScenarioWorkspace>,
    processes: ScenarioProcessRegistry,
    cleanup_resources: ScenarioAdapterResources,
    teardown_report: Option<ScenarioTeardownReport>,
    completion_attempted: bool,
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
        self.evidence = Some(ScenarioEvidenceDraft::new());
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
        let fixture = self.plan().optional_fixture().ok_or_else(|| {
            format!(
                "scenario `{}` constructs its reviewed input programmatically and has no project \
                 fixture binding",
                self.plan().scenario_id()
            )
        })?;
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
        if self.plan().optional_fixture().is_none() {
            return Err(format!(
                "scenario `{}` has constructed input authority and cannot install a fixture copy",
                self.plan().scenario_id()
            ));
        }
        self.install_workspace(ScenarioWorkspace::Fixture(fixture))
    }

    pub fn install_constructed_workspace(&mut self) -> Result<(), String> {
        if self.plan().optional_fixture().is_some() {
            return Err(format!(
                "scenario `{}` has fixture input authority and cannot install a constructed \
                 workspace",
                self.plan().scenario_id()
            ));
        }
        let workspace = ConstructedWorkspace::create().map_err(|error| error.to_string())?;
        self.install_workspace(ScenarioWorkspace::Constructed(workspace))
    }

    fn install_workspace(&mut self, workspace: ScenarioWorkspace) -> Result<(), String> {
        if self.workspace.is_some() {
            return Err("a scenario may own exactly one workspace".to_owned());
        }
        if self.teardown_report.is_some() {
            return Err("a scenario workspace cannot be installed after teardown".to_owned());
        }
        self.workspace = Some(workspace);
        if self
            .plan()
            .metadata()
            .adapters
            .contains(&ScenarioAdapter::RuntimePlay)
        {
            self.install_runtime_play()?;
        }
        if self
            .plan()
            .metadata()
            .adapters
            .contains(&ScenarioAdapter::AssetServer)
        {
            self.install_asset_server()?;
        }
        if self
            .plan()
            .metadata()
            .adapters
            .contains(&ScenarioAdapter::CliProcess)
        {
            self.install_cli_process()?;
        }
        if self
            .plan()
            .metadata()
            .adapters
            .contains(&ScenarioAdapter::EditorUi)
        {
            self.install_editor_ui()?;
        }
        #[cfg(unix)]
        if self
            .plan()
            .metadata()
            .adapters
            .contains(&ScenarioAdapter::EditorSession)
        {
            self.install_editor_session()?;
        }
        #[cfg(unix)]
        if self
            .plan()
            .metadata()
            .adapters
            .contains(&ScenarioAdapter::EditorNdjsonProcess)
        {
            self.install_editor_ndjson_process()?;
        }
        if self
            .plan()
            .metadata()
            .adapters
            .contains(&ScenarioAdapter::GpuReadback)
        {
            self.install_gpu_readback()?;
        }
        if self
            .plan()
            .metadata()
            .adapters
            .contains(&ScenarioAdapter::ImportProcess)
        {
            self.install_import_process()?;
        }
        if self
            .plan()
            .metadata()
            .adapters
            .contains(&ScenarioAdapter::InputFrame)
        {
            self.install_input_frame()?;
        }
        if self
            .plan()
            .metadata()
            .adapters
            .contains(&ScenarioAdapter::Loopback)
        {
            self.install_loopback()?;
        }
        if self
            .plan()
            .metadata()
            .adapters
            .contains(&ScenarioAdapter::ManagedCoreclr)
        {
            self.install_managed_coreclr()?;
        }
        if self
            .plan()
            .metadata()
            .adapters
            .contains(&ScenarioAdapter::NavigationQuery)
        {
            self.install_navigation_query()?;
        }
        if self
            .plan()
            .metadata()
            .adapters
            .contains(&ScenarioAdapter::PersistenceStore)
        {
            self.install_persistence_store()?;
        }
        if self
            .plan()
            .metadata()
            .adapters
            .contains(&ScenarioAdapter::SemanticUi)
        {
            self.install_semantic_ui()?;
        }
        if self
            .plan()
            .metadata()
            .adapters
            .contains(&ScenarioAdapter::PlatformBuild)
        {
            self.install_platform_build()?;
        }
        if self
            .plan()
            .metadata()
            .adapters
            .contains(&ScenarioAdapter::RuntimePlay)
            && self
                .plan()
                .metadata()
                .capabilities
                .contains(&crate::ScenarioCapability::NativeFfi)
        {
            self.install_native_ffi_fixture()?;
        }
        Ok(())
    }

    #[must_use]
    pub fn fixture(&self) -> Option<&FixtureWorkspace> {
        self.workspace.as_ref().and_then(ScenarioWorkspace::fixture)
    }

    pub(in crate::scenario) fn workspace_paths(&self) -> Option<(&Path, &Path)> {
        self.workspace
            .as_ref()
            .map(|workspace| (workspace.working_root(), workspace.scenario_root()))
    }

    pub fn install_runtime_play(&mut self) -> Result<(), String> {
        let metadata = self
            .plan
            .as_ref()
            .ok_or_else(|| "runtime-play installation requires a scenario plan".to_owned())?
            .metadata();
        let declared = metadata.adapters.clone();
        let clock = metadata.clock;
        let randomness = metadata.randomness;
        if !declared.contains(&ScenarioAdapter::RuntimePlay) {
            return Err(self.installed_adapters.reject(
                "adapter `runtime-play` was installed but is not declared by the reviewed scenario",
            ));
        }
        if self.runtime_play.is_some() {
            return Err(self
                .installed_adapters
                .reject("adapter `runtime-play` was installed more than once"));
        }
        let Some((filesystem_root, scenario_root)) = self.workspace_paths() else {
            return Err(self
                .installed_adapters
                .reject("runtime-play installation requires an installed scenario workspace"));
        };
        let filesystem_root = filesystem_root.to_owned();
        let scenario_root = scenario_root.to_owned();
        let adapter = match RuntimePlayAdapter::install(
            clock,
            randomness,
            &filesystem_root,
            &scenario_root,
        ) {
            Ok(adapter) => adapter,
            Err(error) => {
                let error = format!("install adapter `runtime-play`: {error}");
                self.installed_adapters.reject(error.clone());
                return Err(error);
            }
        };
        self.installed_adapters
            .record(&declared, ScenarioAdapter::RuntimePlay)?;
        self.runtime_play = Some(adapter);
        Ok(())
    }

    pub fn runtime_play(&self) -> Result<&RuntimePlayAdapter, String> {
        self.runtime_play
            .as_ref()
            .ok_or_else(|| "runtime-play adapter is not installed".to_owned())
    }

    pub fn runtime_play_mut(&mut self) -> Result<&mut RuntimePlayAdapter, String> {
        self.runtime_play
            .as_mut()
            .ok_or_else(|| "runtime-play adapter is not installed".to_owned())
    }

    pub const fn processes_mut(&mut self) -> &mut ScenarioProcessRegistry {
        &mut self.processes
    }

    pub const fn cleanup_resources_mut(&mut self) -> &mut ScenarioAdapterResources {
        &mut self.cleanup_resources
    }

    pub fn record_observation(&mut self, observation: ObservedObservation) -> Result<(), String> {
        self.evidence_mut()?.record_observation(observation);
        Ok(())
    }

    pub fn record_artifact(&mut self, artifact: ScenarioArtifact) -> Result<(), String> {
        self.evidence_mut()?.record_artifact(artifact)
    }

    pub fn record_negative_control(
        &mut self,
        control_id: &NegativeControlId,
        outcome: MutationOutcome,
        observations: Option<Vec<ObservedObservation>>,
        artifacts: ScenarioArtifactSet,
    ) -> Result<(), String> {
        if self.completion_attempted || self.teardown_report.is_some() {
            return Err("scenario evidence cannot be recorded after completion began".to_owned());
        }
        if self
            .evidence
            .as_ref()
            .is_some_and(|draft| draft.contains_negative_control(control_id))
        {
            return Err(format!(
                "negative control `{control_id}` was recorded more than once"
            ));
        }
        let authority = self
            .plan
            .as_ref()
            .ok_or_else(|| {
                "negative-control evidence requires an installed scenario plan".to_owned()
            })?
            .evidence_authority();
        let evidence = NegativeControlEvidence::from_catalog_attempt(
            authority,
            control_id,
            outcome,
            observations,
            artifacts,
        )
        .map_err(|error| format!("record negative control `{control_id}`: {error}"))?;
        self.evidence_mut()?.record_negative_control(evidence)
    }

    pub fn record_failure(&mut self, failure: ScenarioFailure) -> Result<(), String> {
        self.evidence_mut()?.record_failure(failure);
        Ok(())
    }

    pub fn record_skip(&mut self, skip: ScenarioSkip) -> Result<(), String> {
        self.evidence_mut()?.record_skip(skip);
        Ok(())
    }

    pub fn complete(&mut self) -> Result<ScenarioTeardownReport, String> {
        if self.completion_attempted {
            return Err("scenario completion was attempted more than once".to_owned());
        }
        if self.teardown_report.is_some() {
            return Err(
                "scenario evidence cannot be completed after standalone teardown".to_owned(),
            );
        }
        self.completion_attempted = true;
        let workspace_root = self
            .workspace
            .as_ref()
            .map(|workspace| workspace.working_root().to_owned());
        let installed_adapters = self.installed_adapter_reports();
        let evidence = self
            .evidence
            .take()
            .ok_or_else(|| "scenario completion has no evidence draft".to_owned())?;
        let duration = evidence.elapsed();
        let report = self.teardown()?;
        let plan = self
            .plan
            .take()
            .ok_or_else(|| "scenario completion has no installed scenario plan".to_owned())?;
        let (execution_id, capability_decision, completion_sink) = plan.into_completion();
        let draft = evidence.complete(
            workspace_root,
            installed_adapters,
            capability_decision,
            duration,
        );
        completion_sink.record(&execution_id, draft, report.clone())?;
        Ok(report)
    }

    fn evidence_mut(&mut self) -> Result<&mut ScenarioEvidenceDraft, String> {
        if self.completion_attempted || self.teardown_report.is_some() {
            return Err("scenario evidence cannot be recorded after completion began".to_owned());
        }
        self.evidence
            .as_mut()
            .ok_or_else(|| "scenario evidence requires an installed scenario plan".to_owned())
    }

    fn teardown(&mut self) -> Result<ScenarioTeardownReport, String> {
        if let Some(report) = self.teardown_report.clone() {
            return Ok(report);
        }
        let mut report = ScenarioTeardownReport::new();
        let exit = match self.runtime_play.as_mut() {
            Some(runtime_play) => {
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| runtime_play.exit()))
                {
                    Ok(Ok(())) => ResourceCleanupReport::success("runtime-play", "exit completed"),
                    Ok(Err(error)) => {
                        ResourceCleanupReport::failure("runtime-play", error.to_string())
                    }
                    Err(payload) => ResourceCleanupReport::failure(
                        "runtime-play",
                        format!("exit panicked: {}", panic_payload(payload)),
                    ),
                }
            }
            None => ResourceCleanupReport::success(
                "runtime-play",
                "no runtime-play adapter was installed",
            ),
        };
        report.push(ScenarioTeardownPhase::ExitPlay, exit);
        report.push(
            ScenarioTeardownPhase::TerminateProcessTrees,
            self.processes.terminate_all(),
        );
        let reaping = self.reap_processes_and_revalidate_containment();
        report.push(ScenarioTeardownPhase::ReapProcesses, reaping);
        let mut adapter_cleanup = self.cleanup_resources.close_all();
        match self.plan.as_ref() {
            Some(plan) => {
                let installed_reports = self.installed_adapter_reports();
                adapter_cleanup.failures.extend(
                    self.installed_adapters
                        .validation_failures(plan.metadata(), &installed_reports)
                        .into_iter()
                        .map(|message| ResourceCleanupFailure {
                            resource: "installed-adapter-registry".to_owned(),
                            message,
                        }),
                );
            }
            None => adapter_cleanup.failures.push(ResourceCleanupFailure {
                resource: "installed-adapter-registry".to_owned(),
                message: "adapter installation cannot be validated without a scenario plan"
                    .to_owned(),
            }),
        }
        report.push(ScenarioTeardownPhase::CloseAdapters, adapter_cleanup);
        let processes_reaped = self.processes.all_reaped();
        let adapters_closed = self.cleanup_resources.all_closed();
        let workspace = if processes_reaped && adapters_closed {
            match self.workspace.take() {
                Some(workspace) => {
                    let resource = workspace.resource_name();
                    let root = workspace.scenario_root().display().to_string();
                    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        workspace.remove()
                    })) {
                        Ok(Ok(())) => {
                            ResourceCleanupReport::success(resource, format!("removed {root}"))
                        }
                        Ok(Err(error)) => {
                            ResourceCleanupReport::failure(resource, error.to_string())
                        }
                        Err(payload) => ResourceCleanupReport::failure(
                            resource,
                            format!("removal panicked: {}", panic_payload(payload)),
                        ),
                    }
                }
                None => ResourceCleanupReport::success(
                    "scenario-workspace",
                    "no workspace was installed",
                ),
            }
        } else if !processes_reaped {
            ResourceCleanupReport::failure(
                "scenario-workspace",
                "workspace removal is blocked until every process tree is reaped",
            )
        } else {
            ResourceCleanupReport::failure(
                "scenario-workspace",
                "workspace removal is blocked until every adapter resource is closed",
            )
        };
        report.push(ScenarioTeardownPhase::RemoveWorkspace, workspace);
        self.teardown_report = Some(report.clone());
        Ok(report)
    }

    #[must_use]
    pub const fn teardown_report(&self) -> Option<&ScenarioTeardownReport> {
        self.teardown_report.as_ref()
    }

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

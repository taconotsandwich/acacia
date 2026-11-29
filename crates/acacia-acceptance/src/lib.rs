//! Shared world state and contract validation for Acacia's Gherkin acceptance
//! suite.
//!
//! The whole library is the scenario harness, so it builds only with the
//! `harness` feature: a test that spans two packages links neither it nor the
//! packages the scenarios drive.

#![cfg(feature = "harness")]

// Play input reaches the projects the scenarios play in process only through
// the input package editor's play session extension, and the cursor and text
// input their games ask their windows for only through the window package
// editor's.
#[cfg(feature = "acacia-input")]
extern crate acacia_input_editor;
#[cfg(feature = "acacia-window")]
extern crate acacia_window_editor;

mod bounded_file;
mod bounded_wasm;
mod catalog_check;
mod contract;
mod dotnet_tooling;
mod evidence;
mod executable_artifact;
mod feature_identity;
mod fixture;
mod linked_packages;
mod partition_check;
mod qualification;
mod scenario;
mod summary;

use std::path::{Path, PathBuf};

use acacia_node::NodeFile;
use cucumber::World;

pub use acacia_process_supervisor::ProcessContainmentGuarantee;
pub use acacia_validation::{
    GherkinScenarioId, OracleClass, OracleIndependence, RequirementCriticality, RequirementId,
    ValidationOutcome,
};
pub use catalog_check::check_catalog_evidence;
pub use contract::{
    ANDROID_DEVICE_ID_ENV, ANDROID_TOOLCHAIN_CAPABILITY_ENV, AcceptanceEnvironment, AutomationMode,
    BARE_TOOLCHAIN_CAPABILITY_ENV, COMPLETE_DESCENDANT_CONTAINMENT_CAPABILITY_ENV,
    COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID, CapabilityExecutionDecision, CapabilityExecutionPlan,
    CapabilityPreflightError, CapabilityPreflightOutcome, CapabilityPreflightReason,
    CapabilityPreflightStatus, CapabilityPreflightSummary, CapabilityProbeFacts,
    CapabilityProbeLease, CapabilityProbeRegistry, ClockControl,
    CompleteDescendantContainmentFacts, DOTNET_CAPABILITY_ENV, ExecutionPartition, ExecutionTarget,
    FeatureContractError, FixedTimestep, FixtureLayout, GPU_CAPABILITY_ENV,
    HostCapabilityProbeCollectionError, IOS_DEVICE_ID_ENV, NATIVE_FFI_CAPABILITY_ENV,
    NATIVEAOT_CAPABILITY_ENV, PlatformTarget, ProcessContainmentBackend, RandomnessControl,
    ReviewedFeatureCorpus, ReviewedFeatureExecution, RunnerCapability, ScenarioAdapter,
    ScenarioCapability, ScenarioCaseId, ScenarioCaseMetadata, ScenarioCatalog,
    ScenarioCatalogEntry, ScenarioExecutionId, ScenarioInputAuthority, ScenarioMetadata,
    ScenarioReviewStatus, TARGET_DEVICE_CAPABILITY_ENV, TARGET_DEVICE_RUNNER_PATH_ENV,
    UNIX_EDITOR_HOST_CAPABILITY_ENV, WEB_TOOLCHAIN_CAPABILITY_ENV, WINDOWS_DEVICE_ID_ENV,
    checked_in_scenario_catalog, collect_host_capability_probes, load_features,
    plan_runner_capability_environment, preflight_runner_capability_environment,
    required_runner_capabilities, review_feature_corpus, runtime_scenario_execution_id,
    validate_feature_catalog, validate_feature_metadata, validate_feature_suite,
    validate_runner_capability_declaration_environment, validate_runner_capability_environment,
    validate_step_definitions,
};
pub use evidence::{
    ArtifactLogicalPath, ArtifactLogicalPathError, ArtifactMediaType, ArtifactMediaTypeError,
    AuthorityBindingError, AutomatedEvidenceEnvelope, AutomatedEvidenceReport,
    AutomatedEvidenceRunView, AutomatedRunAuthority, AutomatedRunSubject, CapabilityDecision,
    CapabilityDecisionEvidence, CapabilityDecisionEvidenceError, EVIDENCE_ENV,
    EvidenceAggregationError, EvidenceOutput, ExpectedValueAuthority, ExpectedValueAuthorityKind,
    FINAL_MARKER, HarnessContractCode, HarnessContractCodeError, MANUAL_EVIDENCE_MEDIA_TYPE,
    ManualEvidenceSubmission, ManualJudgment, ManualJudgmentArtifact, ManualJudgmentSummary,
    ManualReviewerIdentityBasis, ManualScenarioJudgment, NegativeControlAttemptEvidence,
    NegativeControlEvidence, NegativeControlEvidenceError, ObservationContract,
    ObservationContractError, ObservationEvaluationError, ObservationExpectation, ObservationId,
    ObservationIdError, ObservationRequirement, ObservationSetContract, ObservationSetError,
    ObservationUnit, ObservationValue, ObservationValueKind, ObservationVerdict,
    ObservedObservation, ProcessExitTerminal, ProcessFailureOutcomeView,
    ScenarioAdapterFailurePhase, ScenarioArtifact, ScenarioArtifactFailureKind, ScenarioArtifactId,
    ScenarioArtifactIdError, ScenarioArtifactSet, ScenarioArtifactSetError,
    ScenarioEvidenceCollector, ScenarioEvidenceInventoryFailure, ScenarioFailure,
    ScenarioFailureCategory, ScenarioFailureConstructionError, ScenarioFailureView,
    ScenarioHookErrorKind, ScenarioHookPhase, ScenarioNegativeControlFailure, ScenarioOutcome,
    ScenarioOutcomeEvidence, ScenarioOutcomeEvidenceError, ScenarioSkip,
    ScenarioSkipConstructionError, ScenarioStepErrorKind, ScenarioStepKind, ScenarioStepPhase,
    ScenarioTeardownEvidence, ScenarioTeardownEvidenceError, ScenarioTeardownNotStarted,
    ScenarioTeardownNotStartedKind, TypedObservation, TypedObservationSet,
};
pub use feature_identity::FeatureCorpusSnapshot;
pub use fixture::{
    FixtureFileIdentity, FixtureIdentity, FixtureIsolationError, FixtureSourceKind,
    FixtureWorkspace, fixture_inventory_digest, identify_fixture_directory_source,
    identify_fixture_source, resolve_fixture_source, resolve_scenario_fixtures,
};
pub use partition_check::check_partition_evidence;
pub use qualification::{
    AcceptanceAggregateQualification, AcceptanceCatalogCounts, AcceptanceEvidenceSubmission,
    AcceptanceExecutionQualification, AcceptanceQualification, AcceptanceQualificationError,
    AcceptanceRunAuthoritySeed, COMPLETE_ACCEPTANCE_CATALOG_MARKER,
    CompleteAcceptanceCatalogQualification, PublishedAcceptanceCatalogArtifact, acceptance_catalog,
    acceptance_catalog_digest, qualify_acceptance_report, qualify_acceptance_reports,
    qualify_complete_acceptance_catalog, qualify_manual_evidence,
    qualify_published_acceptance_catalog, qualify_published_acceptance_report,
};
pub use scenario::{
    AppliedComponentRemovalProjection, AppliedReplicationEntryProjection,
    AppliedReplicationMessageProjection, AssetServerAdapter, CargoProcessAdapter,
    CliProcessAdapter, EditorUiAdapter, ExpectedOnePumpReplication, GpuReadbackAdapter,
    HeadlessCanvas, ImportProcessAdapter, InputFrameAdapter, InstalledAdapterReport,
    InstalledClockControl, InstalledRandomnessControl, LoopbackAdapter, LoopbackCloseStep,
    LoopbackReplicationSession, LoopbackSetupTransition, MalformedPacketCounterObservation,
    ManagedCoreclrAdapter, NavigationQueryAdapter, NetworkHealthProjection, NetworkOracleError,
    NetworkStateProjection, OnePumpReplicationObservation, PersistenceStoreAdapter,
    PlatformBuildAdapter, QuadrantReadbackObservation, ResizeReadbackObservation,
    ReviewedAssetAssertion, ReviewedCliAssertion, ReviewedEditorAssertion, ReviewedGpuAssertion,
    ReviewedHierarchyAssertion, ReviewedImportAssertion, ReviewedInputAction,
    ReviewedInputAssertion, ReviewedInputGiven, ReviewedLoopbackAssertion,
    ReviewedManagedAssertion, ReviewedManagedSdkAssertion, ReviewedNativeScriptAssertion,
    ReviewedNavigationAssertion, ReviewedNostdAssertion, ReviewedPersistenceAction,
    ReviewedPersistenceAssertion, ReviewedPersistenceGiven, ReviewedPlatformBuildAssertion,
    ReviewedPlatformRuntimeAssertion, ReviewedRuntimeAssertion, ReviewedRustFacadeAssertion,
    ReviewedRustFacadeExecution, ReviewedRustFacadeProbe, ReviewedSemanticUiDispatch,
    ReviewedSemanticUiExclusion, ReviewedSemanticUiInput, ReviewedSemanticUiSetup,
    ReviewedUnroutableAssertion, Rgba8ReadbackProjection, RuntimeNode3dProjection,
    RuntimeNodeFileProjection, RuntimePlayAdapter, RuntimeRootNodeProjection,
    RuntimeTransform3dProjection, RuntimeWorldRootsProjection, ScenarioAdapterResources,
    ScenarioCompletionSink, ScenarioPlan, ScenarioProcessId, ScenarioProcessRegistry,
    ScenarioScope, ScenarioTeardownFailure, ScenarioTeardownObservation, ScenarioTeardownPhase,
    ScenarioTeardownPhaseReport, ScenarioTeardownReport, SemanticUiAdapter,
    TARGET_RUNTIME_EXECUTABLE_PATH_ENV, TARGET_RUNTIME_PACKAGE_PATH_ENV, TargetDeviceConfiguration,
    project_complete_node_file, project_named_3d_node, project_world_roots,
    qualify_malformed_packet_counter_atomicity, qualify_one_pump_replication,
    qualify_quadrant_readback, qualify_resize_readback,
};
#[cfg(unix)]
pub use scenario::{EditorNdjsonProcessAdapter, EditorSessionAdapter};
pub use summary::{acceptance_summary, write_acceptance_summary};

/// State threaded through the steps of one scenario.
#[derive(Debug, World)]
pub struct AcceptanceWorld {
    /// Scenario-owned backend, fixture, child processes, adapters, and cleanup evidence.
    pub scope: ScenarioScope,
    /// The world document parsed from the fixture, entered into play mode.
    pub world: Option<NodeFile>,
    /// The world read back after stepping, which the `Then` steps assert on.
    pub snapshot: Option<NodeFile>,
    pub frame: u64,
    reviewed_assets: scenario::ReviewedAssetDriver,
    reviewed_cli: scenario::ReviewedCliDriver,
    reviewed_editor: scenario::ReviewedEditorDriver,
    reviewed_gpu: scenario::ReviewedGpuDriver,
    reviewed_hierarchy: scenario::ReviewedHierarchyDriver,
    reviewed_imports: scenario::ReviewedImportDriver,
    reviewed_input: scenario::ReviewedInputDriver,
    reviewed_loopback: scenario::ReviewedLoopbackDriver,
    reviewed_managed: scenario::ReviewedManagedDriver,
    reviewed_managed_sdk: scenario::ReviewedManagedSdkDriver,
    reviewed_navigation: scenario::ReviewedNavigationDriver,
    reviewed_native_scripts: scenario::ReviewedNativeScriptDriver,
    reviewed_nostd: scenario::ReviewedNostdDriver,
    reviewed_persistence: scenario::ReviewedPersistenceDriver,
    reviewed_platform_build: scenario::ReviewedPlatformBuildDriver,
    reviewed_platform_runtime: scenario::ReviewedPlatformRuntimeDriver,
    reviewed_runtime: scenario::ReviewedRuntimeDriver,
    reviewed_rust_facade: scenario::ReviewedRustFacadeDriver,
    reviewed_semantic_ui: scenario::ReviewedSemanticUiDriver,
    reviewed_unroutable: scenario::ReviewedUnroutableDriver,
}

impl Default for AcceptanceWorld {
    fn default() -> Self {
        initialize_editor_registry_for_default();
        Self {
            scope: Default::default(),
            world: Default::default(),
            snapshot: Default::default(),
            frame: Default::default(),
            reviewed_assets: Default::default(),
            reviewed_cli: Default::default(),
            reviewed_editor: Default::default(),
            reviewed_gpu: Default::default(),
            reviewed_hierarchy: Default::default(),
            reviewed_imports: Default::default(),
            reviewed_input: Default::default(),
            reviewed_loopback: Default::default(),
            reviewed_managed: Default::default(),
            reviewed_managed_sdk: Default::default(),
            reviewed_navigation: Default::default(),
            reviewed_native_scripts: Default::default(),
            reviewed_nostd: Default::default(),
            reviewed_persistence: Default::default(),
            reviewed_platform_build: Default::default(),
            reviewed_platform_runtime: Default::default(),
            reviewed_runtime: Default::default(),
            reviewed_rust_facade: Default::default(),
            reviewed_semantic_ui: Default::default(),
            reviewed_unroutable: Default::default(),
        }
    }
}

fn initialize_editor_registry_for_default() {
    #[cfg(not(test))]
    initialize_editor_registry();
}

#[cfg(not(test))]
fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        linked_packages::register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}

#[cfg(test)]
fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        #[cfg(feature = "acacia-input")]
        acacia_input_editor::register(&mut registry);
        #[cfg(feature = "acacia-window")]
        acacia_window_editor::register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}

/// Return the checked-in feature directory without applying runner overrides.
#[must_use]
pub fn default_features_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/features")
}

#[must_use]
pub fn default_local_fixtures_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

#[must_use]
pub fn default_shared_samples_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("acceptance crate lives at <repo>/crates/acacia-acceptance")
        .join("samples")
}

/// Return the workspace root: the nearest ancestor of the current directory
/// whose `Cargo.toml` declares `[workspace]`.
fn workspace_root() -> Result<PathBuf, String> {
    let mut dir = std::env::current_dir().map_err(|err| err.to_string())?;
    loop {
        let manifest = dir.join("Cargo.toml");
        if manifest.exists() {
            let text = std::fs::read_to_string(&manifest)
                .map_err(|err| format!("read {}: {err}", manifest.display()))?;
            if text.contains("[workspace]") {
                return Ok(dir);
            }
        }
        if !dir.pop() {
            return Err("could not find workspace Cargo.toml".to_string());
        }
    }
}

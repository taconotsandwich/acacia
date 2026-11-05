mod child;
mod output;

use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

use acacia_validation::{OracleClass, OracleIndependence, RequirementCriticality, RequirementId};

pub(super) use self::child::build_and_publish;
pub(super) use self::output::{
    drain_worker_processes, path_entry_exists, read_bounded_regular_file, wait_for_worker_exit,
};
use super::super::executable_artifacts::ExecutableRole;
use super::super::{metadata_with, test_evidence_authority};
use super::artifact::{PlatformBuildArtifact, PlatformBuildCase};
use crate::{
    AcceptanceEnvironment, AutomationMode, CapabilityExecutionDecision, CapabilityPreflightOutcome,
    CapabilityPreflightReason, ClockControl, ExecutionTarget, FixtureIdentity, FixtureSourceKind,
    FixtureWorkspace, GherkinScenarioId, PlatformTarget, RandomnessControl, ScenarioAdapter,
    ScenarioCapability, ScenarioCompletionSink, ScenarioExecutionId, ScenarioMetadata,
    ScenarioPlan, ScenarioScope, collect_host_capability_probes, contract::runner_capability,
    identify_fixture_source, preflight_runner_capability_environment,
    validate_runner_capability_declaration_environment,
};

const FIXTURE_NAME: &str = "c11_platform_build";

static PLATFORM_BUILD_SERIAL: Mutex<()> = Mutex::new(());

struct EnvironmentGuard {
    name: &'static str,
    previous: Option<OsString>,
}

impl EnvironmentGuard {
    fn install(name: &'static str, value: &Path) -> Self {
        let previous = std::env::var_os(name);
        // FIXME: Audit that the environment access only happens in single-threaded code.
        unsafe { std::env::set_var(name, value) };
        Self { name, previous }
    }
}

impl Drop for EnvironmentGuard {
    fn drop(&mut self) {
        if let Some(previous) = &self.previous {
            // FIXME: Audit that the environment access only happens in single-threaded code.
            unsafe { std::env::set_var(self.name, previous) };
        } else {
            // FIXME: Audit that the environment access only happens in single-threaded code.
            unsafe { std::env::remove_var(self.name) };
        }
    }
}

pub(super) struct PlatformBuildScenario {
    source_identity: FixtureIdentity,
    working_root: PathBuf,
    scenario_root: PathBuf,
    scope: ScenarioScope,
}

impl PlatformBuildScenario {
    fn new(case: PlatformBuildCase) -> Result<Self, String> {
        let decision = required_platform_decision(case)?;
        Self::new_with_decision(case, decision)
    }

    fn new_with_decision(
        case: PlatformBuildCase,
        decision: CapabilityExecutionDecision,
    ) -> Result<Self, String> {
        let expected_execution = execution_id(case)?;
        if decision.execution_id() != &expected_execution {
            return Err(format!(
                "platform-build decision identity `{}` is not `{expected_execution}`",
                decision.execution_id()
            ));
        }
        if !decision.qualifies_execution() {
            return Err(format!(
                "positive platform-build scenario `{}` rejected {:?} capability preflight: {:#?}",
                case.as_str(),
                decision.status(),
                decision.outcomes()
            ));
        }

        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let identity = identify_fixture_source(
            FIXTURE_NAME,
            FixtureSourceKind::Local,
            &manifest_dir.join("tests/fixtures"),
            &manifest_dir.join("../../samples"),
        )
        .map_err(|error| format!("capture immutable platform-build fixture identity: {error}"))?;
        let workspace = FixtureWorkspace::copy_from_identity(&identity)
            .map_err(|error| format!("copy platform-build fixture: {error}"))?;
        let working_root = workspace.working_root().to_owned();
        let scenario_root = workspace.scenario_root().to_owned();
        let metadata = platform_metadata(case)?;
        let authority = test_evidence_authority(expected_execution.clone(), metadata.clone());
        let sink_execution = expected_execution.clone();
        let plan = ScenarioPlan::new(
            expected_execution,
            metadata,
            authority,
            Some(identity.clone()),
            decision,
            ScenarioCompletionSink::from_recorder(move |observed, _, _| {
                if observed == &sink_execution {
                    Ok(())
                } else {
                    Err(format!(
                        "platform-build completion identity `{observed}` is not `{sink_execution}`"
                    ))
                }
            }),
        )?;
        let mut scope = ScenarioScope::default();
        scope.install(plan)?;
        scope.install_fixture(workspace)?;
        Ok(Self {
            source_identity: identity,
            working_root,
            scenario_root,
            scope,
        })
    }

    pub(super) fn root(&self) -> &Path {
        &self.working_root
    }

    pub(super) fn run(&mut self, case: PlatformBuildCase) -> Result<PlatformBuildArtifact, String> {
        let artifact =
            crate::scenario::reviewed_platform_build::process::execute(&mut self.scope, case)?;
        self.source_identity
            .validate_current_source()
            .map_err(|error| format!("validate platform-build fixture source: {error}"))?;
        Ok(artifact)
    }

    pub(super) fn finish(mut self) -> Result<(), String> {
        let mut violations = Vec::new();
        match self.scope.complete() {
            Ok(report) if report.is_success() => {}
            Ok(report) => violations.push(format!("platform-build teardown failed: {report}")),
            Err(error) => violations.push(format!("complete platform-build scope: {error}")),
        }
        if self.scenario_root.exists() {
            violations.push(format!(
                "platform-build scenario root remains at {}",
                self.scenario_root.display()
            ));
        }
        if let Err(error) = self.source_identity.validate_current_source() {
            violations.push(format!("platform-build fixture source changed: {error}"));
        }
        if violations.is_empty() {
            Ok(())
        } else {
            Err(violations.join("; "))
        }
    }
}

pub(super) fn run_platform_build_scenario(
    case: PlatformBuildCase,
    inspect: impl FnOnce(&Path, &PlatformBuildArtifact) -> Result<(), String>,
) -> Result<(), String> {
    let _environment = crate::executable_artifact::lock_test_environment();
    let _serial = PLATFORM_BUILD_SERIAL
        .lock()
        .map_err(|_| "platform-build serial execution lock is poisoned".to_owned())?;
    let worker_root = tempfile::tempdir()
        .map_err(|error| format!("create platform-build acceptance worker root: {error}"))?;
    let worker = worker_root
        .path()
        .join(ExecutableRole::AcceptanceTest.file_name());
    fs::copy(
        std::env::current_exe()
            .map_err(|error| format!("resolve platform-build test executable: {error}"))?,
        &worker,
    )
    .map_err(|error| format!("copy platform-build acceptance worker: {error}"))?;
    let worker = worker
        .canonicalize()
        .map_err(|error| format!("canonicalize platform-build acceptance worker: {error}"))?;
    let _worker_environment = EnvironmentGuard::install(
        ExecutableRole::AcceptanceTest.environment_variable(),
        &worker,
    );
    let mut scenario = PlatformBuildScenario::new(case)?;
    let outcome = scenario
        .run(case)
        .and_then(|artifact| inspect(scenario.root(), &artifact));
    let finish = scenario.finish();
    match (outcome, finish) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(error), Ok(())) => Err(error),
        (Ok(()), Err(finish_error)) => Err(finish_error),
        (Err(error), Err(finish_error)) => Err(format!(
            "{error}; platform-build teardown also failed: {finish_error}"
        )),
    }
}

fn required_platform_decision(
    case: PlatformBuildCase,
) -> Result<CapabilityExecutionDecision, String> {
    let requirements = [
        runner_capability(case.capability()),
        runner_capability(ScenarioCapability::CompleteDescendantContainment),
    ];
    for requirement in requirements {
        validate_runner_capability_declaration_environment(requirement).map_err(|reason| {
            format!(
                "required {} capability declaration rejected before probing: {reason:?}",
                case.as_str()
            )
        })?;
    }
    let probes = collect_host_capability_probes(
        &requirements,
        ExecutionTarget::for_platform(AutomationMode::Automated, case.platform_target()),
    )
    .map_err(|error| format!("collect {} capability: {error}", case.as_str()))?;
    let preflight = preflight_runner_capability_environment(&requirements, &probes);
    Ok(CapabilityExecutionDecision::for_test(
        execution_id(case)?,
        preflight.outcomes().to_vec(),
    ))
}

fn platform_metadata(case: PlatformBuildCase) -> Result<ScenarioMetadata, String> {
    let mut metadata = metadata_with(
        BTreeSet::from([ScenarioAdapter::PlatformBuild]),
        ClockControl::None,
        RandomnessControl::None,
    );
    metadata.source_path = PathBuf::from(file!());
    metadata.feature = "Build and platform packaging".to_owned();
    metadata.scenario = case.reviewed_scenario().to_owned();
    metadata.scenario_id = case.scenario_id()?;
    metadata.requirement_id = RequirementId::parse(case.requirement_id())
        .map_err(|error| format!("parse platform-build requirement: {error}"))?;
    metadata.criticality = RequirementCriticality::Required;
    metadata.oracle_class = OracleClass::StructuralInspection;
    metadata.oracle_independence = OracleIndependence::IndependentlyDerived;
    metadata.automation = AutomationMode::Automated;
    metadata.environment = AcceptanceEnvironment::Platform;
    metadata.platform_target = Some(case.platform_target());
    metadata.capabilities = BTreeSet::from([
        case.capability(),
        ScenarioCapability::CompleteDescendantContainment,
    ]);
    Ok(metadata)
}

fn execution_id(case: PlatformBuildCase) -> Result<ScenarioExecutionId, String> {
    Ok(ScenarioExecutionId::ordinary(case.scenario_id()?))
}

impl PlatformBuildCase {
    fn scenario_id(self) -> Result<GherkinScenarioId, String> {
        GherkinScenarioId::parse(match self {
            Self::AndroidRelease => "build-android-staging-001",
            Self::WebRelease => "build-web-export-001",
        })
        .map_err(|error| error.to_string())
    }

    const fn reviewed_scenario(self) -> &'static str {
        match self {
            Self::AndroidRelease => "Android arm64 packaging stages the exact producer artifacts",
            Self::WebRelease => {
                "A Web release bundle exposes the real runtime entry and exact producer inventory"
            }
        }
    }

    const fn requirement_id(self) -> &'static str {
        match self {
            Self::AndroidRelease => "build.android.staging",
            Self::WebRelease => "build.web.export",
        }
    }

    const fn platform_target(self) -> PlatformTarget {
        match self {
            Self::AndroidRelease => PlatformTarget::AndroidArm64,
            Self::WebRelease => PlatformTarget::WebWasm32,
        }
    }

    const fn capability(self) -> ScenarioCapability {
        match self {
            Self::AndroidRelease => ScenarioCapability::AndroidToolchain,
            Self::WebRelease => ScenarioCapability::WebToolchain,
        }
    }
}

#[test]
fn platform_case_metadata_matches_the_closed_feature_identity() {
    for (case, scenario_id, scenario, requirement_id, target) in [
        (
            PlatformBuildCase::AndroidRelease,
            "build-android-staging-001",
            "Android arm64 packaging stages the exact producer artifacts",
            "build.android.staging",
            PlatformTarget::AndroidArm64,
        ),
        (
            PlatformBuildCase::WebRelease,
            "build-web-export-001",
            "A Web release bundle exposes the real runtime entry and exact producer inventory",
            "build.web.export",
            PlatformTarget::WebWasm32,
        ),
    ] {
        let metadata = platform_metadata(case).unwrap();
        assert_eq!(metadata.feature, "Build and platform packaging");
        assert_eq!(metadata.scenario_id.as_str(), scenario_id);
        assert_eq!(metadata.scenario, scenario);
        assert_eq!(metadata.requirement_id.as_str(), requirement_id);
        assert_eq!(metadata.platform_target, Some(target));
    }
}

#[test]
fn missing_containment_backend_cannot_reach_platform_scenario_spawn() {
    let case = PlatformBuildCase::AndroidRelease;
    let requirement = runner_capability(case.capability());
    let containment_facts = crate::CompleteDescendantContainmentFacts::new(
        crate::ProcessContainmentGuarantee::CompleteDescendantTree,
        None,
        crate::ProcessContainmentBackend::Unsupported,
        crate::COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID,
    )
    .unwrap();
    let decision = CapabilityExecutionDecision::for_test(
        execution_id(case).unwrap(),
        vec![
            CapabilityPreflightOutcome::Unavailable {
                requirement,
                reason: CapabilityPreflightReason::ProbeUnavailable {
                    probe_id: "android-build-toolchain".to_owned(),
                    reason: "reviewed missing-toolchain control".to_owned(),
                },
            },
            CapabilityPreflightOutcome::Unavailable {
                requirement: runner_capability(ScenarioCapability::CompleteDescendantContainment),
                reason: CapabilityPreflightReason::InsufficientGuarantee {
                    probe_id: "process-containment".to_owned(),
                    facts: containment_facts.clone(),
                },
            },
        ],
    );
    assert_eq!(
        decision.status(),
        crate::CapabilityPreflightStatus::Unavailable
    );
    assert!(decision.outcomes().iter().any(|outcome| {
        matches!(
            outcome,
            CapabilityPreflightOutcome::Unavailable {
                reason: CapabilityPreflightReason::InsufficientGuarantee { facts, .. },
                ..
            } if facts == &containment_facts
        )
    }));

    let error = match PlatformBuildScenario::new_with_decision(case, decision) {
        Ok(_) => panic!("unavailable platform capability installed a positive scenario"),
        Err(error) => error,
    };

    assert!(error.contains("rejected Unavailable capability preflight"));
    assert!(error.contains("reviewed missing-toolchain control"));
    assert!(error.contains("InsufficientGuarantee"));
}

mod child;
mod output;
mod wasm_bindgen_host;
mod worker_host;

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    time::Duration,
};

use acacia_validation::{OracleClass, OracleIndependence, RequirementCriticality, RequirementId};

pub(super) use self::child::build_and_publish;
pub(super) use self::output::{
    drain_worker_processes, path_entry_exists, read_bounded_regular_file, wait_for_worker_exit,
};
use self::wasm_bindgen_host::prepare_wasm_bindgen;
use self::worker_host::{observed_toolchain_executable_identity, prepare_worker_host};
use super::super::super::{PLATFORM_EXECUTABLE_IDENTITY_ENV, PLATFORM_TOOLCHAIN_PROBE_ENV};
use super::super::executable_artifacts::{ExecutableRole, RequiredExecutableArtifact};
use super::super::{metadata_with, test_evidence_authority};
use super::{
    artifact::{PlatformBuildArtifact, PlatformBuildCase, RESULT_SCHEMA, RESULT_VERSION},
    inventory::validate_tree,
};
use crate::{
    bounded_process::{display_output, BoundedPipeCapture},
    collect_host_capability_probes,
    contract::runner_capability,
    identify_fixture_source, preflight_runner_capability_environment,
    validate_runner_capability_declaration_environment, AcceptanceEnvironment, AutomationMode,
    CapabilityExecutionDecision, CapabilityPreflightOutcome, CapabilityPreflightReason,
    ClockControl, ExecutionTarget, FixtureIdentity, FixtureSourceKind, FixtureWorkspace,
    GherkinScenarioId, PlatformTarget, RandomnessControl, ScenarioAdapter, ScenarioCapability,
    ScenarioCompletionSink, ScenarioExecutionId, ScenarioMetadata, ScenarioPlan, ScenarioScope,
};

const FIXTURE_NAME: &str = "c11_platform_build";
const RESULT_FILE: &str = "platform-build-result.json";
const RESULT_LIMIT: u64 = 512 * 1024;
const WORKER_ROOT_ENV: &str = "ACACIA_ACCEPTANCE_PLATFORM_BUILD_ROOT";
const WORKER_RESULT_ENV: &str = "ACACIA_ACCEPTANCE_PLATFORM_BUILD_RESULT";
const WORKER_TIMEOUT: Duration = Duration::from_secs(3_600);

static PLATFORM_BUILD_SERIAL: Mutex<()> = Mutex::new(());

pub(super) struct PlatformBuildScenario {
    source_identity: FixtureIdentity,
    working_root: PathBuf,
    scenario_root: PathBuf,
    import_worker: RequiredExecutableArtifact,
    wasm_bindgen: Option<RequiredExecutableArtifact>,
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

        let import_worker =
            RequiredExecutableArtifact::from_environment(ExecutableRole::ImportWorker)
                .map_err(|error| format!("capture platform-build import worker: {error}"))?;
        let wasm_bindgen = if case == PlatformBuildCase::WebRelease {
            Some(
                RequiredExecutableArtifact::from_environment(ExecutableRole::WasmBindgen)
                    .map_err(|error| format!("capture exact wasm-bindgen executable: {error}"))?,
            )
        } else {
            None
        };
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
            import_worker,
            wasm_bindgen,
            scope,
        })
    }

    pub(super) fn root(&self) -> &Path {
        &self.working_root
    }

    pub(super) fn run(&mut self, case: PlatformBuildCase) -> Result<PlatformBuildArtifact, String> {
        self.import_worker
            .validate_unchanged()
            .map_err(|error| format!("validate platform-build import worker: {error}"))?;
        let result_path = self.working_root.join(RESULT_FILE);
        if path_entry_exists(&result_path)? {
            return Err(format!(
                "platform-build result already exists at {}",
                result_path.display()
            ));
        }

        let prepared_wasm_bindgen = self
            .wasm_bindgen
            .as_ref()
            .map(|retained| prepare_wasm_bindgen(&self.working_root, retained))
            .transpose()?;
        let worker_host = prepare_worker_host(&self.scenario_root, &self.import_worker)?;
        let mut command = Command::new(worker_host.test_executable());
        command
            .args([
                "--exact",
                case.helper_name(),
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .stdin(Stdio::null());
        BoundedPipeCapture::configure(&mut command);
        let expected_probe_id = self.scope.platform_build()?.probe_id()?;
        let expected_android_sdk_root = self.scope.platform_build()?.android_sdk_root()?;
        self.scope.platform_build()?.configure_child(&mut command)?;
        let expected_toolchain_executable_identity = match &prepared_wasm_bindgen {
            Some(prepared) => self
                .scope
                .platform_build()?
                .web_executable_identity_token(prepared.identity())?,
            None => self
                .scope
                .platform_build()?
                .toolchain_executable_identity_token()?,
        };
        command
            .env(WORKER_ROOT_ENV, &self.working_root)
            .env(WORKER_RESULT_ENV, &result_path)
            .env(
                ExecutableRole::ImportWorker.environment_variable(),
                worker_host.import_worker.canonical_path(),
            );
        if let Some(prepared) = &prepared_wasm_bindgen {
            command.env(
                ExecutableRole::WasmBindgen.environment_variable(),
                prepared.canonical_path(),
            );
        }
        command.env(
            PLATFORM_EXECUTABLE_IDENTITY_ENV,
            &expected_toolchain_executable_identity,
        );
        if command.get_current_dir() != Some(self.working_root.as_path()) {
            return Err(format!(
                "platform-build adapter did not bind child cwd to {}",
                self.working_root.display()
            ));
        }
        let process = self
            .scope
            .processes_mut()
            .spawn(format!("platform-{}-worker", case.as_str()), &mut command)?;
        let stdout = self
            .scope
            .processes_mut()
            .take_stdout(process)?
            .ok_or_else(|| "platform-build worker stdout pipe was not available".to_owned())?;
        let stderr = self
            .scope
            .processes_mut()
            .take_stderr(process)?
            .ok_or_else(|| "platform-build worker stderr pipe was not available".to_owned())?;
        let description = format!("platform {} worker", case.as_str());
        let mut capture = BoundedPipeCapture::from_pipes(stdout, stderr, &description)?;
        let wait = wait_for_worker_exit(
            self.scope.processes_mut(),
            process,
            &mut capture,
            &description,
            WORKER_TIMEOUT,
        );
        let drain = drain_worker_processes(self.scope.processes_mut());
        let output = capture.finish(&description);
        let mut execution_failures = output.issues;
        if let Err(error) = &wait {
            execution_failures.push(error.clone());
        }
        if let Err(error) = drain {
            execution_failures.push(error);
        }
        if !execution_failures.is_empty() {
            return Err(format!(
                "{}; stdout: {}; stderr: {}",
                execution_failures.join("; "),
                display_output(&output.stdout),
                display_output(&output.stderr)
            ));
        }
        let status = wait.expect("successful wait must retain platform worker status");
        if !status.success() {
            return Err(format!(
                "platform {} worker failed with {status}\nstdout:\n{}\nstderr:\n{}",
                case.as_str(),
                display_output(&output.stdout),
                display_output(&output.stderr),
            ));
        }
        self.scope.platform_build()?.validate_retained_inputs()?;
        worker_host.validate_unchanged(&self.import_worker)?;
        if let (Some(prepared), Some(retained)) = (&prepared_wasm_bindgen, &self.wasm_bindgen) {
            prepared.validate_unchanged(retained)?;
            retained
                .validate_unchanged()
                .map_err(|error| format!("validate retained wasm-bindgen executable: {error}"))?;
        }
        self.source_identity
            .validate_current_source()
            .map_err(|error| format!("validate platform-build fixture source: {error}"))?;

        read_result(
            &result_path,
            &self.working_root,
            case,
            &expected_probe_id,
            &expected_toolchain_executable_identity,
            expected_android_sdk_root.as_deref(),
        )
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
        if let Err(error) = self.import_worker.validate_unchanged() {
            violations.push(format!("platform-build import worker changed: {error}"));
        }
        if let Some(wasm_bindgen) = &self.wasm_bindgen {
            if let Err(error) = wasm_bindgen.validate_unchanged() {
                violations.push(format!("retained wasm-bindgen executable changed: {error}"));
            }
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
    let _serial = PLATFORM_BUILD_SERIAL
        .lock()
        .map_err(|_| "platform-build serial execution lock is poisoned".to_owned())?;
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

fn read_result(
    result_path: &Path,
    workspace_root: &Path,
    expected_case: PlatformBuildCase,
    expected_probe_id: &str,
    expected_toolchain_executable_identity: &str,
    expected_android_sdk_root: Option<&Path>,
) -> Result<PlatformBuildArtifact, String> {
    let bytes = read_bounded_regular_file(result_path, RESULT_LIMIT, "platform-build result")?;
    if bytes.is_empty() {
        return Err("platform-build result is empty".to_owned());
    }
    let artifact = serde_json::from_slice::<PlatformBuildArtifact>(&bytes)
        .map_err(|error| format!("parse platform-build result: {error}"))?;
    let canonical = serde_json::to_vec(&artifact)
        .map_err(|error| format!("canonicalize platform-build result: {error}"))?;
    if bytes != canonical {
        return Err("platform-build result is not exact canonical JSON".to_owned());
    }
    artifact.validate_header(expected_case)?;
    if artifact.toolchain_probe_id != expected_probe_id {
        return Err(format!(
            "platform-build child used probe `{}` instead of retained `{expected_probe_id}`",
            artifact.toolchain_probe_id
        ));
    }
    if artifact.toolchain_executable_identity != expected_toolchain_executable_identity {
        return Err(format!(
            "platform-build child used toolchain executable identity `{}` instead of retained \
             `{expected_toolchain_executable_identity}`",
            artifact.toolchain_executable_identity
        ));
    }
    let expected_android_sdk_root = expected_android_sdk_root
        .map(|path| {
            path.to_str().map(str::to_owned).ok_or_else(|| {
                format!("retained Android SDK path is not UTF-8: {}", path.display())
            })
        })
        .transpose()?;
    if artifact.android_sdk_root != expected_android_sdk_root {
        return Err(format!(
            "platform-build child used Android SDK {:?} instead of retained {:?}",
            artifact.android_sdk_root, expected_android_sdk_root
        ));
    }
    validate_tree(
        workspace_root,
        &artifact.linked_root,
        &artifact.linked_files,
    )?;
    validate_tree(
        workspace_root,
        &artifact.bundle_root,
        &artifact.bundle_files,
    )?;
    Ok(artifact)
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
fn typed_unavailable_containment_cannot_reach_platform_scenario_spawn() {
    let case = PlatformBuildCase::AndroidRelease;
    let requirement = runner_capability(case.capability());
    let containment_facts = crate::CompleteDescendantContainmentFacts::new(
        crate::ProcessContainmentGuarantee::CompleteDescendantTree,
        Some(crate::ProcessContainmentGuarantee::ProcessGroupOnly),
        crate::ProcessContainmentBackend::UnixProcessGroup,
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

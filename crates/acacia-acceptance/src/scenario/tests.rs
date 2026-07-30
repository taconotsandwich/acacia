use std::{
    cell::RefCell,
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

use acacia_editor_play::PlayError;
use acacia_node::{parse_node_file, read_node_file};
use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, OracleClass, OracleId, OracleIndependence,
    RequirementCriticality, RequirementId,
};
use cucumber::{
    given,
    writer::Verbosity,
    writer::{basic::Coloring, Basic},
    World,
};
use futures::FutureExt as _;

use super::*;
use crate::{
    contract::{ScenarioEvidenceAuthority, ScenarioEvidencePolicy},
    identify_fixture_source, AcceptanceEnvironment, AutomationMode, CapabilityExecutionDecision,
    ClockControl, ExpectedValueAuthority, FixedTimestep, ObservationContract,
    ObservationExpectation, ObservationId, ObservationRequirement, ObservationSetContract,
    ObservationUnit, ObservationValue, RandomnessControl, ScenarioAdapter, ScenarioCapability,
    ScenarioReviewStatus,
};

mod adapter_installation;
mod asset;
mod editor_import_input_ui;
mod evidence_lifecycle;
use crate::executable_artifact as executable_artifacts;
#[cfg(not(target_arch = "wasm32"))]
mod managed_runtime;
mod negative_control_recording;
mod runtime_partition;
mod runtime_play_lifecycle;
mod runtime_reset;
mod runtime_smoke;
mod runtime_zero_gravity;
mod scripting_persistence_network;

const HELPER_ROLE_ENV: &str = "ACACIA_ACCEPTANCE_SCOPE_HELPER_ROLE";
const HELPER_PID_FILE_ENV: &str = "ACACIA_ACCEPTANCE_SCOPE_HELPER_PID_FILE";
const HELPER_TEST: &str = "scenario::tests::scenario_process_tree_helper";
static NEXT_TEMP_PATH_ID: AtomicU64 = AtomicU64::new(0);

type CompletionRecords = Rc<RefCell<Vec<(ScenarioCompletionDraft, ScenarioTeardownReport)>>>;

fn metadata() -> ScenarioMetadata {
    metadata_with(
        BTreeSet::from([ScenarioAdapter::RuntimePlay]),
        ClockControl::Fixed(FixedTimestep::parse("1/60").unwrap()),
        RandomnessControl::None,
    )
}

fn metadata_with(
    adapters: BTreeSet<ScenarioAdapter>,
    clock: ClockControl,
    randomness: RandomnessControl,
) -> ScenarioMetadata {
    ScenarioMetadata {
        source_path: PathBuf::from("scenario-scope-test.feature"),
        source_line: 1,
        feature: "Scenario scope".to_owned(),
        scenario: "Scenario teardown".to_owned(),
        scenario_id: GherkinScenarioId::parse("runtime-scenario-scope-001").unwrap(),
        cases: Vec::new(),
        requirement_id: RequirementId::parse("runtime.acceptance.scenario-scope").unwrap(),
        criticality: RequirementCriticality::Required,
        oracle_class: OracleClass::StateTransition,
        oracle_independence: OracleIndependence::IndependentlyDerived,
        automation: AutomationMode::Automated,
        clock,
        randomness,
        environment: AcceptanceEnvironment::Headless,
        platform_target: None,
        adapters,
        capabilities: BTreeSet::<ScenarioCapability>::new(),
    }
}

fn test_evidence_policy() -> ScenarioEvidencePolicy {
    let observation_id = ObservationId::parse("scenario.result").unwrap();
    ScenarioEvidencePolicy::new(
        EvidenceDefinitionId::parse("acceptance.runtime-scenario-scope-001").unwrap(),
        OracleId::parse("runtime-scenario-scope-001").unwrap(),
        vec![observation_id.clone()],
        ObservationSetContract::new(vec![ObservationContract::new(
            observation_id,
            ObservationRequirement::Required,
            ObservationUnit::Unitless,
            ObservationExpectation::Exact(ObservationValue::Bool(true)),
            ExpectedValueAuthority::reviewed_literal(EvidenceDigest::from_bytes(
                b"scenario scope reviewed result",
            )),
        )
        .unwrap()])
        .unwrap(),
        Vec::new(),
    )
    .unwrap()
}

fn test_evidence_authority(
    execution_id: ScenarioExecutionId,
    metadata: ScenarioMetadata,
) -> ScenarioEvidenceAuthority {
    ScenarioEvidenceAuthority::for_test(
        execution_id,
        metadata,
        test_evidence_policy(),
        ScenarioReviewStatus::Approved,
    )
}

fn installed_scope(fixture_name: &str) -> (ScenarioScope, CompletionRecords) {
    installed_scope_with_metadata(fixture_name, metadata())
}

fn installed_scope_with_metadata(
    fixture_name: &str,
    metadata: ScenarioMetadata,
) -> (ScenarioScope, CompletionRecords) {
    let (plan, recorded) =
        plan_with_completion_from(fixture_name, FixtureSourceKind::Local, metadata);
    let mut scope = ScenarioScope::default();
    scope.install(plan).unwrap();
    (scope, recorded)
}

fn plan_with_completion(
    fixture_name: &str,
    metadata: ScenarioMetadata,
) -> (ScenarioPlan, CompletionRecords) {
    plan_with_completion_from(fixture_name, FixtureSourceKind::Local, metadata)
}

fn plan_with_completion_from(
    fixture_name: &str,
    source_kind: FixtureSourceKind,
    metadata: ScenarioMetadata,
) -> (ScenarioPlan, CompletionRecords) {
    let fixture = identify_fixture_source(
        fixture_name,
        source_kind,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples"),
    )
    .unwrap();
    let recorded = Rc::new(RefCell::new(Vec::new()));
    let sink_records = Rc::clone(&recorded);
    let expected_id = metadata
        .execution_ids()
        .into_iter()
        .next()
        .expect("ordinary test metadata has one execution identity");
    let plan_id = expected_id.clone();
    let authority = test_evidence_authority(plan_id.clone(), metadata.clone());
    let decision = CapabilityExecutionDecision::for_test(plan_id.clone(), Vec::new());
    let sink = ScenarioCompletionSink::from_recorder(move |execution_id, draft, report| {
        if execution_id != &expected_id {
            return Err(format!(
                "unexpected scenario completion execution identity `{execution_id}`"
            ));
        }
        sink_records.borrow_mut().push((draft, report));
        Ok(())
    });
    let plan = ScenarioPlan::new(plan_id, metadata, authority, fixture, decision, sink).unwrap();
    (plan, recorded)
}

fn install_planned_workspace(scope: &mut ScenarioScope) -> PathBuf {
    let workspace = FixtureWorkspace::copy_from_identity(scope.plan().fixture()).unwrap();
    let root = workspace.scenario_root().to_owned();
    scope.install_fixture(workspace).unwrap();
    root
}

fn scenario_plan(
    execution_id: ScenarioExecutionId,
    metadata: ScenarioMetadata,
) -> Result<ScenarioPlan, String> {
    let fixture = identify_fixture_source(
        "falling_body",
        FixtureSourceKind::Local,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples"),
    )
    .unwrap();
    let authority_id = metadata
        .execution_ids()
        .into_iter()
        .next()
        .ok_or_else(|| "test scenario metadata has no execution identity".to_owned())?;
    let authority = test_evidence_authority(authority_id, metadata.clone());
    let decision = CapabilityExecutionDecision::for_test(execution_id.clone(), Vec::new());
    ScenarioPlan::new(
        execution_id,
        metadata,
        authority,
        fixture,
        decision,
        ScenarioCompletionSink::from_recorder(|_, _, _| Ok(())),
    )
}

#[test]
fn scenario_plan_rejects_a_different_base_scenario_identity() {
    let metadata = metadata();
    let execution_id = ScenarioExecutionId::ordinary(
        GherkinScenarioId::parse("runtime-different-scenario-001").unwrap(),
    );

    let error = scenario_plan(execution_id, metadata).unwrap_err();

    assert!(error.contains("runtime-different-scenario-001"), "{error}");
    assert!(error.contains("runtime-scenario-scope-001"), "{error}");
}

#[test]
fn scenario_plan_rejects_a_case_identity_for_ordinary_metadata() {
    let metadata = metadata();
    let execution_id = ScenarioExecutionId::outline(
        metadata.scenario_id.clone(),
        crate::ScenarioCaseId::parse("unreviewed-case").unwrap(),
    );

    let error = scenario_plan(execution_id, metadata).unwrap_err();

    assert!(error.contains("unreviewed-case"), "{error}");
    assert!(error.contains("not declared by metadata"), "{error}");
}

#[test]
fn scenario_plan_accepts_only_reviewed_outline_cases() {
    let mut metadata = metadata();
    metadata.cases = vec![crate::ScenarioCaseMetadata::reviewed(
        crate::ScenarioCaseId::parse("reviewed-case").unwrap(),
        1,
    )
    .unwrap()];
    let reviewed = ScenarioExecutionId::outline(
        metadata.scenario_id.clone(),
        crate::ScenarioCaseId::parse("reviewed-case").unwrap(),
    );
    assert!(scenario_plan(reviewed, metadata.clone()).is_ok());

    let unreviewed = ScenarioExecutionId::outline(
        metadata.scenario_id.clone(),
        crate::ScenarioCaseId::parse("unreviewed-case").unwrap(),
    );
    assert!(scenario_plan(unreviewed, metadata).is_err());
}

#[test]
fn scenario_teardown_exits_active_play_mode() {
    let (mut scope, recorded) = installed_scope("falling_body");
    let root = install_planned_workspace(&mut scope);
    let world_path = scope
        .fixture()
        .unwrap()
        .working_root()
        .join("assets/worlds/main.acacia");
    let world = parse_node_file(&read_node_file(&world_path).unwrap()).unwrap();
    scope.runtime_play_mut().unwrap().enter(&world).unwrap();
    assert!(scope.runtime_play().unwrap().snapshot().is_ok());

    let report = scope.complete().unwrap();

    assert!(report.is_success(), "{report}");
    assert!(matches!(
        scope.runtime_play().unwrap().snapshot(),
        Err(PlayError::NotActive)
    ));
    assert!(!root.exists());
    let recorded = recorded.borrow();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].1, report);
}

#[cfg(unix)]
#[test]
fn scenario_teardown_terminates_child_process_tree() {
    let (mut scope, _) = installed_scope("falling_body");
    install_planned_workspace(&mut scope);
    let pid_file = unique_pid_file("tree");
    let mut command = helper_command("root", Some(&pid_file));
    scope
        .processes_mut()
        .spawn("root-with-leaf", &mut command)
        .unwrap();
    let process_ids = wait_for_process_ids(&pid_file, 2);

    let report = scope.complete().unwrap();

    assert!(report.is_success(), "{report}");
    for process_id in process_ids {
        wait_until_process_is_gone(process_id);
    }
    let reap = report
        .phases()
        .iter()
        .find(|phase| phase.phase == ScenarioTeardownPhase::ReapProcesses)
        .unwrap();
    assert!(reap
        .observations
        .iter()
        .any(|observation| observation.detail.contains("containment")
            && observation.detail.contains("empty")));
    let _ = fs::remove_file(pid_file);
}

#[test]
fn scenario_teardown_runs_after_step_failure() {
    let (output, reports) = run_controlled_scenario("a controlled step failure");

    assert!(output.contains("controlled step failure"), "{output}");
    assert!(output.contains("Step failed:"), "{output}");
    assert_eq!(reports.len(), 1);
    assert_complete_teardown(&reports[0]);
}

#[test]
fn scenario_teardown_runs_after_skipped_step() {
    let (output, reports) = run_controlled_scenario("an intentionally undefined step");

    assert!(
        output.contains("Given an intentionally undefined step"),
        "{output}"
    );
    assert!(output.contains("Step skipped:"), "{output}");
    assert_eq!(reports.len(), 1);
    assert_complete_teardown(&reports[0]);
}

fn run_controlled_scenario(step: &str) -> (String, Vec<ScenarioTeardownReport>) {
    let (plan, recorded) = plan_with_completion("falling_body", metadata());
    let feature_root = unique_feature_directory();
    fs::create_dir(&feature_root).unwrap();
    fs::write(
        feature_root.join("teardown.feature"),
        format!("Feature: teardown\n  Scenario: controlled lifecycle\n    Given {step}\n"),
    )
    .unwrap();
    let hook_plan = Rc::new(RefCell::new(Some(plan)));
    let writer =
        Basic::new::<crate::AcceptanceWorld>(Vec::new(), Coloring::Never, Verbosity::Default);
    let writer = futures::executor::block_on(
        crate::AcceptanceWorld::cucumber()
            .max_concurrent_scenarios(1)
            .before(move |_, _, _, world| {
                let plan = hook_plan
                    .borrow_mut()
                    .take()
                    .expect("the controlled scenario plan is installed exactly once");
                async move {
                    world.scope.install(plan).unwrap();
                }
                .boxed_local()
            })
            .after(|_, _, _, _, world| {
                async move {
                    world.unwrap().scope.complete().unwrap();
                }
                .boxed_local()
            })
            .with_writer(writer)
            .with_default_cli()
            .run(feature_root.clone()),
    );
    fs::remove_dir_all(feature_root).unwrap();

    let output = String::from_utf8(writer.inner_writer().to_vec()).unwrap();
    let reports = recorded
        .borrow()
        .iter()
        .map(|(_, report)| report.clone())
        .collect();
    (output, reports)
}

fn assert_complete_teardown(report: &ScenarioTeardownReport) {
    assert_eq!(
        report
            .phases()
            .iter()
            .map(|phase| phase.phase)
            .collect::<Vec<_>>(),
        [
            ScenarioTeardownPhase::ExitPlay,
            ScenarioTeardownPhase::TerminateProcessTrees,
            ScenarioTeardownPhase::ReapProcesses,
            ScenarioTeardownPhase::CloseAdapters,
            ScenarioTeardownPhase::RemoveWorkspace,
        ]
    );
}

#[given("a controlled step failure")]
fn controlled_step_failure(_: &mut crate::AcceptanceWorld) {
    panic!("controlled step failure");
}

#[cfg(unix)]
#[test]
fn scenario_workspace_is_removed_only_after_process_reaping() {
    let (mut scope, _) = installed_scope("falling_body");
    let workspace_root = install_planned_workspace(&mut scope);
    let mut command = helper_command("leaf", None);
    let process = scope
        .processes_mut()
        .spawn("workspace-holder", &mut command)
        .unwrap();
    let process_id = scope.processes_mut().root_pid(process).unwrap();
    let observed = Rc::new(RefCell::new(false));
    let adapter_observed = Rc::clone(&observed);
    let adapter_root = workspace_root.clone();
    scope
        .cleanup_resources_mut()
        .register("ordering-probe", move || {
            if process_exists(process_id) {
                return Err("adapter close ran before process reaping".to_owned());
            }
            if !adapter_root.exists() {
                return Err("workspace was removed before adapter close".to_owned());
            }
            *adapter_observed.borrow_mut() = true;
            Ok(())
        })
        .unwrap();

    let report = scope.teardown().unwrap();

    assert!(report.is_success(), "{report}");
    assert!(*observed.borrow());
    assert!(!workspace_root.exists());
}

#[test]
fn all_adapter_handles_close_after_one_fails() {
    let (mut scope, _) = installed_scope("falling_body");
    let workspace_root = install_planned_workspace(&mut scope);
    let calls = Rc::new(RefCell::new(Vec::new()));
    for (name, fails) in [("first", false), ("second", true), ("third", false)] {
        let calls = Rc::clone(&calls);
        scope
            .cleanup_resources_mut()
            .register(name, move || {
                calls.borrow_mut().push(name);
                if fails {
                    Err("controlled close failure".to_owned())
                } else {
                    Ok(())
                }
            })
            .unwrap();
    }

    let report = scope.teardown().unwrap();

    assert!(!report.is_success());
    assert_eq!(calls.borrow().as_slice(), ["third", "second", "first"]);
    assert!(!workspace_root.exists());
    assert!(report.failures().any(
        |failure| failure.phase == ScenarioTeardownPhase::CloseAdapters
            && failure.resource == "second"
    ));
}

#[test]
fn all_adapter_handles_close_after_one_panics() {
    let (mut scope, _) = installed_scope("falling_body");
    let workspace_root = install_planned_workspace(&mut scope);
    let calls = Rc::new(RefCell::new(Vec::new()));
    for name in ["first", "panicking", "third"] {
        let calls = Rc::clone(&calls);
        scope
            .cleanup_resources_mut()
            .register(name, move || {
                calls.borrow_mut().push(name);
                assert_ne!(name, "panicking", "controlled adapter close panic");
                Ok(())
            })
            .unwrap();
    }

    let report = scope.teardown().unwrap();

    assert!(!report.is_success());
    assert_eq!(calls.borrow().as_slice(), ["third", "panicking", "first"]);
    assert!(!workspace_root.exists());
    assert!(report.failures().any(|failure| {
        failure.phase == ScenarioTeardownPhase::CloseAdapters
            && failure.resource == "panicking"
            && failure.message.contains("controlled adapter close panic")
    }));
}

#[test]
fn completion_is_recorded_exactly_once() {
    let (mut scope, recorded) = installed_scope("falling_body");
    install_planned_workspace(&mut scope);
    let closes = Rc::new(RefCell::new(0_u32));
    let close_count = Rc::clone(&closes);
    scope
        .cleanup_resources_mut()
        .register("once", move || {
            *close_count.borrow_mut() += 1;
            Ok(())
        })
        .unwrap();

    let first = scope.complete().unwrap();
    let second = scope.complete().unwrap_err();

    assert!(first.is_success(), "{first}");
    assert!(second.contains("more than once"), "{second}");
    assert_eq!(*closes.borrow(), 1);
    assert_eq!(recorded.borrow().len(), 1);
}

#[test]
fn drop_emergency_cleanup_does_not_record_success() {
    let (mut scope, recorded) = installed_scope("falling_body");
    let workspace_root = install_planned_workspace(&mut scope);

    drop(scope);

    assert!(!workspace_root.exists());
    assert!(recorded.borrow().is_empty());
}

#[test]
fn plan_rejects_a_different_fixture_selection() {
    let (scope, _) = installed_scope("falling_body");

    let error = scope
        .fixture_identity(FixtureSourceKind::Shared, "core")
        .unwrap_err();

    assert!(error.contains("rather than shared fixture `core`"));
}

#[test]
#[ignore = "subprocess helper"]
fn scenario_process_tree_helper() {
    let role = std::env::var_os(HELPER_ROLE_ENV).expect("helper role must be provided");
    if role == "leaf" {
        loop {
            thread::sleep(Duration::from_millis(100));
        }
    }
    assert_eq!(role, "root");
    let pid_file = PathBuf::from(
        std::env::var_os(HELPER_PID_FILE_ENV).expect("root helper requires a PID file"),
    );
    let mut leaf = helper_command("leaf", None).spawn().unwrap();
    fs::write(pid_file, format!("{} {}", std::process::id(), leaf.id())).unwrap();
    let _ = leaf.wait();
}

fn helper_command(role: &str, pid_file: Option<&Path>) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", HELPER_TEST, "--ignored", "--nocapture"])
        .env(HELPER_ROLE_ENV, role)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(pid_file) = pid_file {
        command.env(HELPER_PID_FILE_ENV, pid_file);
    }
    command
}

fn unique_pid_file(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "acacia-acceptance-{label}-{}-{}.pids",
        std::process::id(),
        NEXT_TEMP_PATH_ID.fetch_add(1, Ordering::Relaxed)
    ))
}

fn unique_feature_directory() -> PathBuf {
    std::env::temp_dir().join(format!(
        "acacia-acceptance-feature-{}-{}",
        std::process::id(),
        NEXT_TEMP_PATH_ID.fetch_add(1, Ordering::Relaxed)
    ))
}

fn wait_for_process_ids(path: &Path, expected: usize) -> Vec<u32> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(contents) = fs::read_to_string(path) {
            let process_ids = contents
                .split_whitespace()
                .map(|field| field.parse::<u32>().unwrap())
                .collect::<Vec<_>>();
            if process_ids.len() == expected {
                return process_ids;
            }
        }
        assert!(
            Instant::now() < deadline,
            "helper did not publish its process identifiers"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(unix)]
fn wait_until_process_is_gone(process_id: u32) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while process_exists(process_id) {
        assert!(
            Instant::now() < deadline,
            "process {process_id} survived scenario teardown"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(unix)]
fn process_exists(process_id: u32) -> bool {
    Command::new("/bin/kill")
        .args(["-0", &process_id.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

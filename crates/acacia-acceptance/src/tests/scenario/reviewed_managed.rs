use std::{
    cell::RefCell,
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

use acacia_script_cs::hosting::hostfxr::Hostfxr;
use acacia_validation::MutationOutcome;

use super::*;
use crate::executable_artifact::lock_test_environment;
use crate::{
    AcceptanceWorld, CapabilityPreflightOutcome, CapabilityProbeFacts, CapabilityProbeLease,
    FeatureCorpusSnapshot, FixtureSourceKind, ProcessContainmentGuarantee, ReviewedFeatureCorpus,
    ReviewedManagedAssertion, ScenarioExecutionId, contract::runner_capability,
    dotnet_tooling::discover_tooling_hostfxr,
};

extern "C" fn native_ffi_marker() -> u32 {
    acacia_script_cs::host_marker::ACACIA_FFI_ABI_V1
}

struct EnvironmentGuard {
    previous: Option<OsString>,
}

impl EnvironmentGuard {
    fn install(worker: &Path) -> Self {
        let name =
            crate::executable_artifact::ExecutableRole::AcceptanceTest.environment_variable();
        let previous = std::env::var_os(name);
        // FIXME: Audit that the environment access only happens in single-threaded code.
        unsafe { std::env::set_var(name, worker) };
        Self { previous }
    }
}

impl Drop for EnvironmentGuard {
    fn drop(&mut self) {
        let name =
            crate::executable_artifact::ExecutableRole::AcceptanceTest.environment_variable();
        if let Some(previous) = &self.previous {
            // FIXME: Audit that the environment access only happens in single-threaded code.
            unsafe { std::env::set_var(name, previous) };
        } else {
            // FIXME: Audit that the environment access only happens in single-threaded code.
            unsafe { std::env::remove_var(name) };
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
struct ManagedEvidenceProjection {
    observations: BTreeMap<String, ObservationValue>,
    controls: Vec<(String, MutationOutcome)>,
}

#[test]
fn reviewed_managed_scenarios_record_the_exact_catalog_evidence() {
    let _environment_lock = lock_test_environment();
    let worker_root = tempfile::tempdir().unwrap();
    let worker = exact_worker_copy(worker_root.path());
    let _environment = EnvironmentGuard::install(&worker);
    let reviewed = reviewed_corpus();

    let abi = execute(
        &reviewed,
        "managed-abi-marker-001",
        &[
            ReviewedManagedAssertion::AbiMarker,
            ReviewedManagedAssertion::SessionReadiness,
            ReviewedManagedAssertion::EngineAssemblyProvenance,
        ],
    );
    assert_eq!(
        abi.observations,
        BTreeMap::from([
            (
                "handshake.abi-marker".to_owned(),
                ObservationValue::U64(65_537),
            ),
            (
                "session.readiness".to_owned(),
                text(
                    "managed-play-loaded=true; script-dispatch-ready=true; \
                     data-dispatch-ready=true; play-dispatch-ready=true",
                ),
            ),
            (
                "assembly.provenance".to_owned(),
                text(
                    "role=engine-assembly; resolved path, byte length, and digest equal the \
                     pre-setup producer artifact",
                ),
            ),
        ])
    );
    assert_eq!(
        abi.controls,
        [
            (
                "control.managed-abi-marker.not-ready".to_owned(),
                MutationOutcome::Caught,
            ),
            (
                "control.managed-abi-marker.wrong-assembly-provenance".to_owned(),
                MutationOutcome::Caught,
            ),
            (
                "control.managed-abi-marker.wrong-marker".to_owned(),
                MutationOutcome::Caught,
            ),
        ]
    );

    let lifecycle = execute(
        &reviewed,
        "managed-lifecycle-001",
        &[
            ReviewedManagedAssertion::LifecycleTrace,
            ReviewedManagedAssertion::AttachmentConsumed,
            ReviewedManagedAssertion::TeardownOrder,
        ],
    );
    assert_eq!(
        lifecycle.observations,
        BTreeMap::from([
            (
                "lifecycle.trace".to_owned(),
                text("Awake, OnEnable, Start, Update(1), Update(2), OnDisable, OnDestroy",),
            ),
            (
                "attachment.consumed-count".to_owned(),
                ObservationValue::U64(1),
            ),
            (
                "teardown.order".to_owned(),
                text("managed session teardown completes before fixture workspace removal"),
            ),
        ])
    );
    assert!(lifecycle.controls.is_empty());

    let fields = execute(
        &reviewed,
        "managed-field-boundary-001",
        &[
            ReviewedManagedAssertion::FieldProjection,
            ReviewedManagedAssertion::FieldRejectionControls,
        ],
    );
    assert_eq!(
        fields.observations,
        BTreeMap::from([
            (
                "script.type-name".to_owned(),
                text("AcaciaAcceptance.ManagedRuntime.FieldBoundaryProbe"),
            ),
            ("script.type-id".to_owned(), text("0xff9c537acb73adec"),),
            ("layout.fingerprint".to_owned(), text("0xcd4a516f8e521c96"),),
            ("layout.blob-size".to_owned(), ObservationValue::U64(8)),
            ("layout.blob-alignment".to_owned(), ObservationValue::U64(4),),
            (
                "layout.fixed-fields".to_owned(),
                text("Health(type-tag=1, offset=0), Speed(type-tag=0, offset=4)"),
            ),
            (
                "layout.dynamic-fields".to_owned(),
                text("Label(type-tag=13, dynamic-kind=0, element-tag=0, key-tag=0)"),
            ),
            (
                "values.managed-health".to_owned(),
                ObservationValue::I64(137)
            ),
            (
                "values.native-health".to_owned(),
                ObservationValue::I64(137)
            ),
            ("values.managed-speed-bits".to_owned(), text("0x40200000"),),
            ("values.native-speed-bits".to_owned(), text("0x40200000"),),
            ("values.managed-label".to_owned(), text("reviewed-field"),),
            ("values.native-label".to_owned(), text("reviewed-field")),
            (
                "controls.rejection-trace".to_owned(),
                text(
                    "wrong-layout-fingerprint=>registration-commit-quarantined with the healthy \
                     subset registered; swapped-field-identities=>registration-commit-quarantined \
                     with the healthy subset registered; missing-required-export=>function-not-found \
                     before native mutation",
                ),
            ),
        ])
    );
    assert!(fields.controls.is_empty());
}

fn execute(
    reviewed: &ReviewedFeatureCorpus,
    scenario_id: &str,
    assertions: &[ReviewedManagedAssertion],
) -> ManagedEvidenceProjection {
    let (mut world, drafts) = reviewed_managed_world(reviewed, scenario_id);
    world.prepare_reviewed_managed_given().unwrap();
    world.execute_reviewed_managed_when().unwrap();
    for assertion in assertions {
        world.record_reviewed_managed_then(*assertion).unwrap();
    }
    assert!(world.scope.complete().unwrap().is_success());

    let drafts = drafts.borrow();
    assert_eq!(drafts.len(), 1);
    let draft = &drafts[0];
    let observations = draft
        .observations
        .iter()
        .map(|observation| {
            (
                observation.id().as_str().to_owned(),
                observation.value().clone(),
            )
        })
        .collect();
    let mut controls = draft
        .negative_controls
        .iter()
        .map(|control| {
            (
                control.control_id().as_str().to_owned(),
                control.mutation().outcome(),
            )
        })
        .collect::<Vec<_>>();
    controls.sort_by(|left, right| left.0.cmp(&right.0));
    ManagedEvidenceProjection {
        observations,
        controls,
    }
}

fn reviewed_managed_world(
    reviewed: &ReviewedFeatureCorpus,
    scenario_id: &str,
) -> (AcceptanceWorld, Rc<RefCell<Vec<ScenarioCompletionDraft>>>) {
    let metadata = reviewed
        .metadata()
        .iter()
        .find(|metadata| metadata.scenario_id.as_str() == scenario_id)
        .unwrap()
        .clone();
    let execution_id = ScenarioExecutionId::ordinary(metadata.scenario_id.clone());
    let authority = reviewed.evidence_authority(&execution_id).unwrap();
    let fixture = crate::identify_fixture_source(
        "managed_runtime",
        FixtureSourceKind::Local,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples"),
    )
    .unwrap();
    let decision = capability_decision(execution_id.clone());
    let drafts = Rc::new(RefCell::new(Vec::new()));
    let sink_drafts = Rc::clone(&drafts);
    let sink = ScenarioCompletionSink::from_recorder(move |_, draft, _| {
        sink_drafts.borrow_mut().push(draft);
        Ok(())
    });
    let plan = ScenarioPlan::new(
        execution_id,
        metadata,
        authority,
        Some(fixture),
        decision,
        sink,
    )
    .unwrap();
    let mut world = AcceptanceWorld::default();
    world.scope.install(plan).unwrap();
    (world, drafts)
}

fn capability_decision(execution_id: ScenarioExecutionId) -> CapabilityExecutionDecision {
    let executable = std::env::current_exe().unwrap().canonicalize().unwrap();
    let native_ffi = CapabilityProbeLease::from_native_ffi_probe(
        "reviewed-managed-native-ffi",
        CapabilityProbeFacts::NativeFfi {
            library_path: executable,
            loaded_symbol: "acacia_ffi_get_abi_version".to_owned(),
            abi_marker: acacia_script_cs::host_marker::ACACIA_FFI_ABI_V1,
        },
        native_ffi_marker,
    )
    .unwrap();
    let host_path = discover_tooling_hostfxr().unwrap().canonicalize().unwrap();
    let runtime_version = host_path
        .parent()
        .and_then(Path::file_name)
        .and_then(OsStr::to_str)
        .unwrap()
        .to_owned();
    let hostfxr = Hostfxr::load(&host_path).unwrap();
    let dotnet = CapabilityProbeLease::from_dotnet_probe(
        "reviewed-managed-dotnet",
        CapabilityProbeFacts::Dotnet {
            host_path,
            runtime_version,
        },
        hostfxr,
    )
    .unwrap();
    let containment = CapabilityProbeLease::complete_descendant_containment_for_test(
        "reviewed-managed-containment",
        || Some(ProcessContainmentGuarantee::CompleteDescendantTree),
    );
    CapabilityExecutionDecision::for_test(
        execution_id,
        vec![
            CapabilityPreflightOutcome::Available {
                requirement: runner_capability(ScenarioCapability::NativeFfi),
                probe: native_ffi,
            },
            CapabilityPreflightOutcome::Available {
                requirement: runner_capability(ScenarioCapability::Dotnet),
                probe: dotnet,
            },
            CapabilityPreflightOutcome::Available {
                requirement: runner_capability(ScenarioCapability::CompleteDescendantContainment),
                probe: containment,
            },
        ],
    )
}

fn reviewed_corpus() -> ReviewedFeatureCorpus {
    let repository_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let snapshot = FeatureCorpusSnapshot::capture(
        repository_root.join("crates/acacia-acceptance/tests/features"),
    )
    .unwrap();
    crate::checked_in_scenario_catalog()
        .review(&repository_root, snapshot)
        .unwrap()
}

fn exact_worker_copy(parent: &Path) -> PathBuf {
    let source = std::env::current_exe().unwrap().canonicalize().unwrap();
    let destination =
        parent.join(crate::executable_artifact::ExecutableRole::AcceptanceTest.file_name());
    fs::copy(source, &destination).unwrap();
    destination.canonicalize().unwrap()
}

fn text(value: &str) -> ObservationValue {
    ObservationValue::Text(value.to_owned())
}

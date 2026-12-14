use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

use acacia_script_cs::hosting::hostfxr::Hostfxr;

use super::*;
use crate::executable_artifact::{ExecutableLocations, ExecutableRole, acceptance_test_worker};
use crate::{
    AcceptanceWorld, CapabilityPreflightOutcome, CapabilityProbeFacts, CapabilityProbeLease, FixtureSourceKind,
    ProcessContainmentGuarantee, ReviewedManagedAssertion, ScenarioExecutionId,
    dotnet_tooling::discover_tooling_hostfxr, host_probe::runner_capability, load_features, parse_feature_metadata,
};

extern "C" fn native_ffi_marker() -> u32 {
    acacia_script_cs::host_marker::ACACIA_FFI_ABI_VERSION
}

#[test]
fn reviewed_managed_scenarios_verify_abi_lifecycle_and_field_contracts() {
    let worker_root = tempfile::tempdir().unwrap();
    let worker = exact_worker_copy(worker_root.path());
    let metadata = feature_metadata();

    execute(
        &metadata,
        "managed-abi-marker-001",
        &worker,
        &[
            ReviewedManagedAssertion::AbiMarker,
            ReviewedManagedAssertion::SessionReadiness,
            ReviewedManagedAssertion::EngineAssemblyProvenance,
        ],
    );

    execute(
        &metadata,
        "managed-lifecycle-001",
        &worker,
        &[
            ReviewedManagedAssertion::LifecycleTrace,
            ReviewedManagedAssertion::AttachmentConsumed,
            ReviewedManagedAssertion::TeardownOrder,
        ],
    );

    execute(
        &metadata,
        "managed-field-boundary-001",
        &worker,
        &[
            ReviewedManagedAssertion::FieldProjection,
            ReviewedManagedAssertion::FieldRejectionControls,
        ],
    );
}

fn execute(
    all_metadata: &[ScenarioMetadata],
    scenario_id: &str,
    worker: &Path,
    assertions: &[ReviewedManagedAssertion],
) {
    let mut world = reviewed_managed_world(all_metadata, scenario_id, worker);
    world.prepare_reviewed_managed_given().unwrap();
    world.execute_reviewed_managed_when().unwrap();
    for assertion in assertions {
        world.record_reviewed_managed_then(*assertion).unwrap();
    }
    assert!(world.scope.complete().unwrap().is_success());
}

fn reviewed_managed_world(all_metadata: &[ScenarioMetadata], scenario_id: &str, worker: &Path) -> AcceptanceWorld {
    let metadata = all_metadata
        .iter()
        .find(|metadata| metadata.scenario_id.as_str() == scenario_id)
        .unwrap()
        .clone();
    let execution_id = ScenarioExecutionId::ordinary(metadata.scenario_id.clone());
    let fixture = crate::identify_fixture_source(
        "managed_runtime",
        FixtureSourceKind::Local,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples"),
    )
    .unwrap();
    let decision = capability_decision(execution_id.clone());
    let plan = ScenarioPlan::new(execution_id, metadata, Some(fixture), decision).unwrap();
    crate::initialize_editor_registry();
    let mut world = AcceptanceWorld::default();
    world.scope.cleanup_resources = ScenarioAdapterResources::with_executables(
        ExecutableLocations::default().with(ExecutableRole::AcceptanceTest, worker),
    );
    world.scope.install(plan).unwrap();
    world
}

fn capability_decision(execution_id: ScenarioExecutionId) -> CapabilityExecutionDecision {
    let executable = std::env::current_exe().unwrap().canonicalize().unwrap();
    let native_ffi = CapabilityProbeLease::from_native_ffi_probe(
        "reviewed-managed-native-ffi",
        CapabilityProbeFacts::NativeFfi {
            library_path: executable,
            loaded_symbol: "acacia_ffi_get_abi_version".to_owned(),
            abi_marker: acacia_script_cs::host_marker::ACACIA_FFI_ABI_VERSION,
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
    let containment =
        CapabilityProbeLease::complete_descendant_containment_for_test("reviewed-managed-containment", || {
            Some(ProcessContainmentGuarantee::CompleteDescendantTree)
        });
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

fn feature_metadata() -> Vec<ScenarioMetadata> {
    let features = load_features(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/features")).unwrap();
    parse_feature_metadata(&features).unwrap()
}

fn exact_worker_copy(parent: &Path) -> PathBuf {
    let source = acceptance_test_worker();
    let destination = parent.join(ExecutableRole::AcceptanceTest.file_name());
    fs::copy(source, &destination).unwrap();
    destination.canonicalize().unwrap()
}

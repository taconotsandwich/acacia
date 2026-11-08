use std::{
    fs,
    path::{Component, Path},
};

use acacia_script_cs::hosting::nativeaot::ManagedVersionFn;
use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, GherkinScenarioId, MutationId, NegativeControlId,
    OracleId,
};

use super::{runtime::ManagedRuntimeHarness, worker::ManagedWorkerScenario};
use crate::bounded_file::read_bounded_nofollow_regular_file;
use crate::scenario::reviewed_managed::{
    ManagedAbiObservation, ManagedAbiViolation, ManagedProducerArtifact,
    ManagedProducerFileArtifact, ManagedWorkerArtifact, ManagedWorkerCase, ManagedWorkerResult,
    observe_managed_abi, publish_worker_result, qualify_managed_abi, worker_paths,
};

const SCENARIO_ID: &str = "managed-abi-marker-001";
const EVIDENCE_ID: &str = "acceptance.managed-abi-marker-001";
const MAX_ENGINE_ASSEMBLY_BYTES: u64 = 128 * 1024 * 1024;
const WRONG_ENGINE_ASSEMBLY_PATH: &str =
    "managed-artifacts/bin/ManagedRuntimeFixture/release/ManagedRuntimeFixture.dll";

#[derive(Clone, Copy)]
struct ManagedAbiControl {
    control_id: &'static str,
    mutation_id: &'static str,
    mutation: ManagedAbiMutation,
    detected_as: ManagedAbiViolation,
}

#[derive(Clone, Copy)]
enum ManagedAbiMutation {
    WrongMarker,
    NotReady,
    WrongAssemblyProvenance,
}

#[test]
fn real_managed_abi_marker_initializes_one_ready_project_session() {
    let mut scenario = ManagedWorkerScenario::new();
    let outcome = scenario.run(ManagedWorkerCase::AbiReadiness);
    scenario.finish();
    let artifact = outcome.expect("real managed ABI child must succeed");
    let observation = observe_managed_abi(&artifact).expect("extract managed ABI observation");

    qualify_managed_abi(&observation).unwrap();
    assert_control_detection(&observation);
    assert_eq!(artifact.teardown.detached_scripts, 0);
    assert!(
        artifact
            .producer
            .files
            .iter()
            .any(|file| file.role == "engine-assembly")
    );
    match artifact.result {
        ManagedWorkerResult::AbiReadiness {
            abi_version,
            managed_play_loaded,
            script_dispatch_ready,
            data_dispatch_ready,
            play_dispatch_ready,
            engine_assembly,
        } => {
            assert_eq!(abi_version, 65_537);
            assert!(managed_play_loaded);
            assert!(script_dispatch_ready);
            assert!(data_dispatch_ready);
            assert!(play_dispatch_ready);
            assert_eq!(engine_assembly.role, "engine-assembly");
        }
        other => panic!("ABI worker returned the wrong result: {other:?}"),
    }
}

#[test]
#[ignore = "isolated managed ABI worker; invoke only through its parent scenario"]
fn managed_abi_readiness_worker() {
    let (root, result_path, clock) = worker_paths();
    let mut harness = ManagedRuntimeHarness::open(&root, clock);
    let producer = harness.producer();
    harness.setup();
    let host = acacia_runtime::shared_coreclr_host(
        &harness.fixture.runtime_config(),
        acacia_script_cs::hosting::abi::ManagedHostKind::Editor,
    )
    .expect("reuse the production CoreCLR host");
    let engine = acacia_runtime::shared_coreclr_engine_bridge_dll(&harness.fixture.engine())
        .expect("reuse the production editor engine assembly");
    // SAFETY: `NativeEntry.GetVersion` is a parameterless
    // `UnmanagedCallersOnly` method returning `int`, the `ManagedVersionFn`
    // signature, and the shared host stays loaded for the process.
    let version: ManagedVersionFn = unsafe {
        host.runtime().get_function_pointer(
            &engine,
            "Acacia.Engine.NativeEntry, Acacia.Engine",
            "GetVersion",
        )
    }
    .expect("resolve the public managed ABI marker");
    // SAFETY: the version entry takes no arguments and only returns a value.
    let abi_version = unsafe { version() };
    let engine_assembly = resolved_engine_provenance(&root, &engine, &producer);
    let (managed_play_loaded, script_dispatch_ready, data_dispatch_ready, play_dispatch_ready) =
        harness.readiness();
    let result = ManagedWorkerResult::AbiReadiness {
        abi_version,
        managed_play_loaded,
        script_dispatch_ready,
        data_dispatch_ready,
        play_dispatch_ready,
        engine_assembly,
    };
    let teardown = harness.finish(0);
    let artifact = ManagedWorkerArtifact::new(
        ManagedWorkerCase::AbiReadiness,
        clock,
        producer,
        result,
        teardown,
    );
    publish_worker_result(&result_path, &artifact);
}

fn managed_abi_controls() -> [ManagedAbiControl; 3] {
    [
        ManagedAbiControl {
            control_id: "control.managed-abi-marker.wrong-marker",
            mutation_id: "mutation.managed-abi-marker.wrong-marker",
            mutation: ManagedAbiMutation::WrongMarker,
            detected_as: ManagedAbiViolation::WrongMarker,
        },
        ManagedAbiControl {
            control_id: "control.managed-abi-marker.not-ready",
            mutation_id: "mutation.managed-abi-marker.not-ready",
            mutation: ManagedAbiMutation::NotReady,
            detected_as: ManagedAbiViolation::NotReady,
        },
        ManagedAbiControl {
            control_id: "control.managed-abi-marker.wrong-assembly-provenance",
            mutation_id: "mutation.managed-abi-marker.wrong-assembly-provenance",
            mutation: ManagedAbiMutation::WrongAssemblyProvenance,
            detected_as: ManagedAbiViolation::WrongAssemblyProvenance,
        },
    ]
}

fn assert_control_detection(baseline: &ManagedAbiObservation) {
    GherkinScenarioId::parse(SCENARIO_ID).expect("reviewed managed ABI scenario ID is canonical");
    OracleId::parse(SCENARIO_ID).expect("reviewed managed ABI oracle ID is canonical");
    EvidenceDefinitionId::parse(EVIDENCE_ID)
        .expect("reviewed managed ABI evidence ID is canonical");
    for control in managed_abi_controls() {
        NegativeControlId::parse(control.control_id)
            .expect("reviewed managed ABI control ID is canonical");
        MutationId::parse(control.mutation_id)
            .expect("reviewed managed ABI mutation ID is canonical");
        let mut mutated = baseline.clone();
        match control.mutation {
            ManagedAbiMutation::WrongMarker => mutated.abi_version = 0,
            ManagedAbiMutation::NotReady => {
                mutated.managed_play_loaded = false;
                mutated.script_dispatch_ready = false;
                mutated.data_dispatch_ready = false;
                mutated.play_dispatch_ready = false;
            }
            ManagedAbiMutation::WrongAssemblyProvenance => {
                mutated.resolved_engine_assembly.role = "gameplay-assembly".to_owned();
                mutated.resolved_engine_assembly.path = WRONG_ENGINE_ASSEMBLY_PATH.to_owned();
                mutated.resolved_engine_assembly.digest =
                    EvidenceDigest::from_bytes(b"wrong Acacia.Engine assembly");
            }
        }
        assert_eq!(
            qualify_managed_abi(&mutated),
            Err(control.detected_as),
            "same managed ABI oracle missed control `{}` / mutation `{}`",
            control.control_id,
            control.mutation_id
        );
    }
}

fn resolved_engine_provenance(
    root: &Path,
    engine: &Path,
    producer: &ManagedProducerArtifact,
) -> ManagedProducerFileArtifact {
    let metadata = fs::symlink_metadata(engine)
        .unwrap_or_else(|error| panic!("inspect resolved Acacia.Engine assembly: {error}"));
    assert!(
        metadata.is_file() && !metadata.file_type().is_symlink(),
        "resolved Acacia.Engine assembly must be one regular file"
    );
    let relative = engine
        .strip_prefix(root)
        .expect("resolved Acacia.Engine assembly remains fixture-owned");
    let mut components = Vec::new();
    for component in relative.components() {
        let Component::Normal(component) = component else {
            panic!("resolved Acacia.Engine assembly has a non-normal relative path");
        };
        components.push(
            component
                .to_str()
                .expect("resolved Acacia.Engine assembly path is UTF-8"),
        );
    }
    let expected = producer
        .files
        .iter()
        .find(|file| file.role == "engine-assembly")
        .expect("producer records the expected Acacia.Engine assembly");
    let bytes = read_bounded_nofollow_regular_file(
        engine,
        "resolved Acacia.Engine assembly",
        MAX_ENGINE_ASSEMBLY_BYTES,
        Some(expected.byte_length),
    )
    .expect("read the resolved Acacia.Engine assembly through one bounded no-follow handle");
    ManagedProducerFileArtifact {
        role: "engine-assembly".to_owned(),
        path: components.join("/"),
        byte_length: bytes.len() as u64,
        digest: EvidenceDigest::from_bytes(&bytes),
    }
}

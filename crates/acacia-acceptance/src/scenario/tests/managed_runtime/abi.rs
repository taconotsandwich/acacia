use acacia_script_cs::hosting::nativeaot::ManagedVersionFn;

use super::{
    artifact::{ManagedWorkerArtifact, ManagedWorkerCase, ManagedWorkerResult},
    runtime::ManagedRuntimeHarness,
    worker::{publish_worker_result, worker_paths, ManagedWorkerScenario},
};

const REVIEWED_MANAGED_ABI: i32 = 1;

#[test]
fn real_managed_abi_marker_initializes_one_ready_project_session() {
    let mut scenario = ManagedWorkerScenario::new();
    let outcome = scenario.run(ManagedWorkerCase::AbiReadiness);
    scenario.finish();
    let artifact = outcome.expect("real managed ABI child must succeed");

    assert_eq!(artifact.teardown.detached_scripts, 0);
    assert!(artifact
        .producer
        .files
        .iter()
        .any(|file| file.role == "engine-assembly"));
    match artifact.result {
        ManagedWorkerResult::AbiReadiness {
            abi_version,
            managed_play_loaded,
            script_dispatch_ready,
            data_dispatch_ready,
            play_dispatch_ready,
        } => {
            assert_eq!(abi_version, REVIEWED_MANAGED_ABI);
            assert!(managed_play_loaded);
            assert!(script_dispatch_ready);
            assert!(data_dispatch_ready);
            assert!(play_dispatch_ready);
        }
        other => panic!("ABI worker returned the wrong result: {other:?}"),
    }
}

#[test]
#[ignore = "isolated managed ABI worker; invoke only through its parent scenario"]
fn managed_abi_readiness_worker() {
    let (root, result_path) = worker_paths();
    let mut harness = ManagedRuntimeHarness::open(&root);
    harness.setup();
    let host = acacia_runtime::shared_coreclr_host(&harness.fixture.runtime_config())
        .expect("reuse the production CoreCLR host");
    let engine = acacia_runtime::shared_coreclr_engine_bridge_dll(&harness.fixture.engine())
        .expect("reuse the production editor engine assembly");
    let pointer = host
        .runtime()
        .get_function_pointer(
            &engine,
            "Acacia.Engine.NativeEntry, Acacia.Engine",
            "GetVersion",
        )
        .expect("resolve the public managed ABI marker");
    let version: ManagedVersionFn = unsafe { std::mem::transmute(pointer) };
    let abi_version = unsafe { version() };
    let (managed_play_loaded, script_dispatch_ready, data_dispatch_ready, play_dispatch_ready) =
        harness.readiness();
    let producer = harness.producer();
    let result = ManagedWorkerResult::AbiReadiness {
        abi_version,
        managed_play_loaded,
        script_dispatch_ready,
        data_dispatch_ready,
        play_dispatch_ready,
    };
    let teardown = harness.finish(0);
    let artifact =
        ManagedWorkerArtifact::new(ManagedWorkerCase::AbiReadiness, producer, result, teardown);
    publish_worker_result(&result_path, &artifact);
}

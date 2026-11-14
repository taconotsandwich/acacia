use super::{
    runtime::{LIFECYCLE_SCRIPT_NAME, LIFECYCLE_SCRIPT_TYPE_ID, ManagedRuntimeHarness},
    worker::ManagedWorkerScenario,
};
use crate::scenario::reviewed_managed::{
    ManagedWorkerArtifact, ManagedWorkerCase, ManagedWorkerResult, publish_worker_result,
    worker_paths,
};

const EXPECTED_TRACE: &[&str] = &[
    "Awake",
    "OnEnable",
    "Start",
    "Update(1)",
    "Update(2)",
    "OnDisable",
    "OnDestroy",
];

#[test]
fn real_managed_script_self_destroy_has_one_exact_lifecycle_trace() {
    let mut scenario = ManagedWorkerScenario::new();
    let outcome = scenario.run(ManagedWorkerCase::Lifecycle);
    scenario.finish();
    let artifact = outcome.expect("real managed lifecycle child must succeed");

    assert_eq!(artifact.teardown.detached_scripts, 0);
    match artifact.result {
        ManagedWorkerResult::Lifecycle {
            trace,
            attachment_count_after_first_update,
            entity_alive_after_second_update,
            attachment_alive_after_second_update,
        } => {
            assert_eq!(
                trace,
                EXPECTED_TRACE
                    .iter()
                    .map(|event| (*event).to_owned())
                    .collect::<Vec<_>>()
            );
            assert_eq!(attachment_count_after_first_update, 1);
            assert!(!entity_alive_after_second_update);
            assert!(!attachment_alive_after_second_update);
        }
        other => panic!("lifecycle worker returned the wrong result: {other:?}"),
    }
}

#[test]
#[ignore = "isolated managed lifecycle worker; invoke only through its parent scenario"]
fn managed_lifecycle_worker() {
    let (root, result_path, clock) = worker_paths();
    let mut harness = ManagedRuntimeHarness::open(&root, clock);
    let entity = harness.stage_script(LIFECYCLE_SCRIPT_NAME, &acacia_binary::Table::new());
    harness.setup();
    let type_id = harness.type_id(LIFECYCLE_SCRIPT_NAME, LIFECYCLE_SCRIPT_TYPE_ID);

    harness.update_controlled_frame();
    let attachment_count_after_first_update = harness
        .app
        .world
        .get_resource::<acacia_scripting_core::ManagedScriptStore>()
        .map_or(0, |store| usize::from(store.contains(entity, type_id)));
    harness.update_controlled_frame();

    let entity_alive_after_second_update = harness.app.world.is_alive(entity);
    let attachment_alive_after_second_update = harness
        .app
        .world
        .get_resource::<acacia_scripting_core::ManagedScriptStore>()
        .is_some_and(|store| store.contains(entity, type_id));
    let trace = harness
        .evidence_bytes()
        .into_iter()
        .map(event_name)
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let producer = harness.producer();
    let result = ManagedWorkerResult::Lifecycle {
        trace,
        attachment_count_after_first_update,
        entity_alive_after_second_update,
        attachment_alive_after_second_update,
    };
    let teardown = harness.finish(0);
    let artifact = ManagedWorkerArtifact::new(
        ManagedWorkerCase::Lifecycle,
        clock,
        producer,
        result,
        teardown,
    );
    publish_worker_result(&result_path, &artifact);
}

fn event_name(event: u8) -> &'static str {
    match event {
        1 => "Awake",
        2 => "OnEnable",
        3 => "Start",
        4 => "Update(1)",
        5 => "Update(2)",
        6 => "OnDisable",
        7 => "OnDestroy",
        other => panic!("unknown managed lifecycle event {other}"),
    }
}

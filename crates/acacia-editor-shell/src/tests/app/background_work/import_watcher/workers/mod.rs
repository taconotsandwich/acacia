
use super::*;
use acacia_asset::ImportTarget;
use acacia_import::{ImportFailureContext, ImportFailureKind, ImportFailurePhase};

fn source_failure() -> ImportFailure {
    ImportFailure::new(
        ImportFailurePhase::Analysis,
        ImportFailureKind::ImporterRejected,
        ImportTarget::default(),
        ImportFailureContext::Source {
            source_path: "assets/failed.test".to_string(),
            source_key: None,
            asset_id: None,
            importer_id: Some("test.importer".to_string()),
        },
        "fixture importer rejected the source",
    )
    .expect("valid source failure")
}

#[test]
fn worker_terminal_message_preserves_import_failures_and_separates_panics() {
    let job_id = EditorJobId::from_u64(17);
    let failure = source_failure();

    let message = import_worker_terminal_message(job_id, Ok(Err(failure.clone())));
    let ImportWorkerMessage::ImportFailed {
        job_id: failed_job_id,
        failure: received,
    } = message
    else {
        panic!("structured import failure must retain its typed message");
    };
    assert_eq!(failed_job_id, job_id);
    assert_eq!(received, failure);

    let message = import_worker_terminal_message(
        job_id,
        Err(Box::new("coordinator panic") as Box<dyn std::any::Any + Send>),
    );
    let ImportWorkerMessage::WorkerFailed {
        job_id: failed_job_id,
        error,
    } = message
    else {
        panic!("coordinator panic must remain an infrastructure failure");
    };
    assert_eq!(failed_job_id, job_id);
    assert_eq!(error, "the auto-import worker thread panicked");
}

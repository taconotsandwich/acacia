use std::thread::JoinHandle;

use acacia_editor::session::EditorJobId;
use acacia_import::{
    ImportBatchCancellation, ImportBatchCompletion, ImportFailure, ImportOptions,
    ProjectImportService,
};

use super::events::{ImportDependencyIndex, ImportWorkerMessage};
use super::ImportFlight;

pub(super) fn reap_finished_threads(worker_threads: &mut Vec<JoinHandle<()>>) -> usize {
    let mut reaped = 0;
    let mut active = Vec::with_capacity(worker_threads.len());
    for worker in worker_threads.drain(..) {
        if worker.is_finished() {
            let _ = worker.join();
            reaped += 1;
        } else {
            active.push(worker);
        }
    }
    *worker_threads = active;
    reaped
}

pub(super) fn cancel_and_join_threads(
    in_flight: &mut Option<ImportFlight>,
    worker_threads: &mut Vec<JoinHandle<()>>,
) {
    if let Some(flight) = in_flight.as_ref() {
        flight.request_cancel(flight.job_id);
    }
    for worker in worker_threads.drain(..) {
        let _ = worker.join();
    }
    *in_flight = None;
}

fn dependency_index_result(
    import_service: &ProjectImportService,
) -> Result<ImportDependencyIndex, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        import_service
            .dependency_index()
            .map_err(|error| error.to_string())
    }))
    .unwrap_or_else(|_| Err("dependency tracking refresh panicked".to_string()))
}

fn generation_dependency_index_result(
    import_service: &ProjectImportService,
    generation_sha256: &acacia_asset::Sha256Digest,
) -> Result<ImportDependencyIndex, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        import_service
            .dependency_index_for_generation(generation_sha256)
            .map_err(|error| error.to_string())
    }))
    .unwrap_or_else(|_| Err("dependency tracking refresh panicked".to_string()))
}

pub(super) fn spawn_import_worker(
    tx: std::sync::mpsc::Sender<ImportWorkerMessage>,
    job_id: EditorJobId,
    import_service: ProjectImportService,
    cancel: ImportBatchCancellation,
    batch: Vec<String>,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let _ = tx.send(ImportWorkerMessage::Started {
            job_id,
            count: batch.len(),
        });
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let paths = batch
                .iter()
                .map(|relative| import_service.project_root().join(relative))
                .collect::<Vec<_>>();
            let completion = import_service.import_files_with_progress(
                &paths,
                ImportOptions::default(),
                &cancel,
                |progress| {
                    let _ = tx.send(ImportWorkerMessage::Progress { job_id, progress });
                },
            )?;
            let dependency_index = match &completion {
                ImportBatchCompletion::Published {
                    generation_sha256, ..
                } => Some(generation_dependency_index_result(
                    &import_service,
                    generation_sha256,
                )),
                ImportBatchCompletion::Cancelled => None,
            };
            Ok::<_, acacia_import::ImportFailure>((completion, dependency_index))
        }));
        let message = import_worker_terminal_message(job_id, result);
        let _ = tx.send(message);
    })
}

type ImportWorkerCompletion = (
    ImportBatchCompletion,
    Option<Result<ImportDependencyIndex, String>>,
);

fn import_worker_terminal_message(
    job_id: EditorJobId,
    result: std::thread::Result<Result<ImportWorkerCompletion, ImportFailure>>,
) -> ImportWorkerMessage {
    match result {
        Ok(Ok((completion, dependency_index))) => ImportWorkerMessage::Completed {
            job_id,
            completion,
            dependency_index,
        },
        Ok(Err(failure)) => ImportWorkerMessage::ImportFailed { job_id, failure },
        Err(_) => ImportWorkerMessage::WorkerFailed {
            job_id,
            error: "the auto-import worker thread panicked".to_string(),
        },
    }
}

pub(super) fn spawn_dependency_index_refresh(
    tx: std::sync::mpsc::Sender<ImportWorkerMessage>,
    import_service: ProjectImportService,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let dependency_index = dependency_index_result(&import_service);
        let _ = tx.send(ImportWorkerMessage::DependencyIndexRefreshed { dependency_index });
    })
}

#[cfg(test)]
mod tests {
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
}

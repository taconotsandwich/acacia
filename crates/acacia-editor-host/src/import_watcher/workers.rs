use std::thread::JoinHandle;

use acacia_asset::FailedLoad;
use acacia_editor::session::EditorJobId;
use acacia_editor::state::ConsoleEntry;
use acacia_import::{
    FailedLoadRetry, ImportBatchCancellation, ImportBatchCompletion, ImportFailure, ImportOptions, ProjectImportService,
};

use super::ImportFlight;
use super::events::ImportWorkerMessage;
use super::pending::ImportDependencyIndex;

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

pub(super) fn cancel_and_join_threads(in_flight: &mut Option<ImportFlight>, worker_threads: &mut Vec<JoinHandle<()>>) {
    if let Some(flight) = in_flight.as_ref() {
        flight.request_cancel(flight.job_id);
    }
    for worker in worker_threads.drain(..) {
        let _ = worker.join();
    }
    *in_flight = None;
}

fn dependency_index_result(import_service: &ProjectImportService) -> Result<ImportDependencyIndex, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        import_service.dependency_index().map_err(|error| error.to_string())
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
    options: ImportOptions,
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
            let completion = import_service.import_files_with_progress(&paths, options, &cancel, |progress| {
                let _ = tx.send(ImportWorkerMessage::Progress { job_id, progress });
            })?;
            let dependency_index = match &completion {
                ImportBatchCompletion::Published { generation_sha256, .. } => {
                    Some(generation_dependency_index_result(&import_service, generation_sha256))
                }
                ImportBatchCompletion::Cancelled => None,
            };
            Ok::<_, acacia_import::ImportFailure>((completion, dependency_index))
        }));
        let message = import_worker_terminal_message(job_id, result);
        let _ = tx.send(message);
    })
}

type ImportWorkerCompletion = (ImportBatchCompletion, Option<Result<ImportDependencyIndex, String>>);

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

/// Ask the import service to import again from source the published output
/// `failed` names. A reimport reports as a published batch; any other answer
/// settles the job with a console entry saying why nothing was imported.
pub(super) fn spawn_failed_load_retry(
    tx: std::sync::mpsc::Sender<ImportWorkerMessage>,
    job_id: EditorJobId,
    import_service: ProjectImportService,
    failed: FailedLoad,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let _ = tx.send(ImportWorkerMessage::Started { job_id, count: 1 });
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            import_service.retry_failed_load(&failed)
        }));
        let message = match result {
            Ok(Ok(FailedLoadRetry::Reimported { outcomes })) => match published_generation(&import_service) {
                Ok(generation_sha256) => {
                    let dependency_index = generation_dependency_index_result(&import_service, &generation_sha256);
                    ImportWorkerMessage::Completed {
                        job_id,
                        completion: ImportBatchCompletion::Published {
                            outcomes,
                            generation_sha256,
                            // A failed-load retry does not report the
                            // generation it began from. It records no undo
                            // step, so nothing reads it.
                            base_generation_sha256: None,
                            compiled_diagnostics: Vec::new(),
                        },
                        dependency_index: Some(dependency_index),
                    }
                }
                Err(error) => ImportWorkerMessage::WorkerFailed { job_id, error },
            },
            Ok(Ok(FailedLoadRetry::Off)) => ImportWorkerMessage::FailedLoadSettled {
                job_id,
                entry: ConsoleEntry::warn(
                    format!(
                        "Asset {} failed to load: {}. `[assets] import_cache_retry` is off, so its import cache stays.",
                        failed.asset_id, failed.message
                    ),
                    "assets",
                ),
            },
            Ok(Ok(FailedLoadRetry::Changed)) => ImportWorkerMessage::FailedLoadSettled {
                job_id,
                entry: ConsoleEntry::info(
                    format!(
                        "Asset {} was imported again since it failed to load; its current import loads instead.",
                        failed.asset_id
                    ),
                    "assets",
                ),
            },
            Ok(Ok(FailedLoadRetry::AlreadyRetried)) => ImportWorkerMessage::FailedLoadSettled {
                job_id,
                entry: ConsoleEntry::error(
                    format!(
                        "Asset {} failed to load: {}; its import cache was cleared and it was imported again \
                         from source, which failed too.",
                        failed.asset_id, failed.message
                    ),
                    "assets",
                ),
            },
            Ok(Err(failure)) => ImportWorkerMessage::ImportFailed { job_id, failure },
            Err(_) => ImportWorkerMessage::WorkerFailed {
                job_id,
                error: "the failed load retry worker thread panicked".to_string(),
            },
        };
        let _ = tx.send(message);
    })
}

/// The generation the import service published last.
fn published_generation(import_service: &ProjectImportService) -> Result<acacia_asset::Sha256Digest, String> {
    acacia_asset::ProjectImportStore::open(import_service.project_root())
        .map_err(|error| error.to_string())?
        .generation_sha256()
        .cloned()
        .ok_or_else(|| "the import published no generation".to_string())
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
#[path = "../tests/import_watcher/workers/mod.rs"]
mod tests;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

use acacia_editor::session::EditorJobId;
use acacia_import::{ImportOptions, ProjectImportService};

use super::events::{ImportDependencyIndex, ImportWorkerMessage};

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

pub(super) fn spawn_import_worker(
    tx: std::sync::mpsc::Sender<ImportWorkerMessage>,
    job_id: EditorJobId,
    import_service: ProjectImportService,
    cancel: Arc<AtomicBool>,
    batch: Vec<String>,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let _ = tx.send(ImportWorkerMessage::Started {
            job_id,
            count: batch.len(),
        });
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut transaction = import_service.begin()?;
            let mut outcomes = Vec::new();
            let mut failures = Vec::new();
            let cancelled = visit_until_cancelled(&batch, &cancel, |rel| {
                let source_file = import_service.project_root().join(rel);
                if !source_file.is_file() {
                    return;
                }
                let outcome = transaction
                    .import_file_with_options(&source_file, ImportOptions { force: true });
                match outcome {
                    Ok(outcome) => outcomes.push(outcome),
                    Err(failure) => failures.push(failure),
                }
            });
            transaction.commit()?;
            let dependency_index = dependency_index_result(&import_service);
            Ok::<_, acacia_import::ImportFailure>((outcomes, failures, dependency_index, cancelled))
        }));
        let message = match result {
            Ok(Ok((outcomes, failures, dependency_index, cancelled))) => {
                ImportWorkerMessage::Completed {
                    job_id,
                    outcomes,
                    failures,
                    dependency_index,
                    cancelled,
                }
            }
            Ok(Err(error)) => ImportWorkerMessage::Failed {
                job_id,
                error: error.to_string(),
            },
            Err(_) => ImportWorkerMessage::Failed {
                job_id,
                error: "the auto-import worker thread panicked".to_string(),
            },
        };
        let _ = tx.send(message);
    })
}

pub(super) fn visit_until_cancelled<T>(
    items: &[T],
    cancel: &AtomicBool,
    mut visit: impl FnMut(&T),
) -> bool {
    for item in items {
        if cancel.load(Ordering::SeqCst) {
            return true;
        }
        visit(item);
    }
    cancel.load(Ordering::SeqCst)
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

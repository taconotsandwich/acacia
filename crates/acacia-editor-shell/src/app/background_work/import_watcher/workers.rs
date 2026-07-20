use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use acacia_editor::project::{self, ProjectImportOptions};
use acacia_editor::session::EditorJobId;

use super::events::{ImportFailure, ImportWorkerMessage};

pub(super) fn spawn_import_worker(
    tx: std::sync::mpsc::Sender<ImportWorkerMessage>,
    job_id: EditorJobId,
    project_dir: PathBuf,
    import_lock: Arc<Mutex<()>>,
    cancel: Arc<AtomicBool>,
    batch: Vec<String>,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let _ = tx.send(ImportWorkerMessage::Started {
            job_id,
            count: batch.len(),
        });
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut outcomes = Vec::new();
            let mut failures = Vec::new();
            let cancelled = visit_until_cancelled(&batch, &cancel, |rel| {
                let source_file = project_dir.join(rel);
                if !source_file.is_file() {
                    return;
                }
                let outcome = {
                    let _guard = import_lock
                        .lock()
                        .unwrap_or_else(|poison| poison.into_inner());
                    project::import_project_file_headless(
                        &project_dir,
                        &source_file,
                        ProjectImportOptions::new(true),
                    )
                };
                match outcome {
                    Ok(outcome) => outcomes.push(outcome),
                    Err(error) => failures.push(ImportFailure {
                        path: rel.clone(),
                        error: error.to_string(),
                    }),
                }
            });
            let dependency_index = project::project_import_dependency_index(&project_dir)
                .map_err(|error| error.to_string());
            (outcomes, failures, dependency_index, cancelled)
        }));
        let message = match result {
            Ok((outcomes, failures, dependency_index, cancelled)) => {
                ImportWorkerMessage::Completed {
                    job_id,
                    outcomes,
                    failures,
                    dependency_index,
                    cancelled,
                }
            }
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
    project_dir: PathBuf,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let dependency_index = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            project::project_import_dependency_index(&project_dir)
                .map_err(|error| error.to_string())
        }))
        .unwrap_or_else(|_| Err("dependency tracking refresh panicked".to_string()));
        let _ = tx.send(ImportWorkerMessage::DependencyIndexRefreshed { dependency_index });
    })
}

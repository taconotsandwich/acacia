use std::path::PathBuf;
use std::sync::PoisonError;

use acacia_import_protocol::{ImportFailure, ImportFailureKind};

use crate::pipeline::{
    ImportBatchCancellation, ImportBatchCompletion, ImportBatchProgress, ImportBatchProgressReporter, ImportBatchRun,
    ImportOptions, ImportOutcome, ImportReport,
};

use super::ProjectImportService;

pub(super) enum ProjectImportBatch<'a> {
    All,
    Files {
        paths: &'a [PathBuf],
        options: ImportOptions,
    },
}

impl ProjectImportService {
    pub(super) fn run_import_all_report(&self) -> Result<(Vec<ImportOutcome>, ImportReport), ImportFailure> {
        let cancellation = self
            .inner
            .factory
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .batch_cancellation();
        let (completion, report) =
            self.import_batch_with_progress_report(ProjectImportBatch::All, &cancellation, &mut |_| {})?;
        match completion {
            ImportBatchCompletion::Published { outcomes, .. } => Ok((outcomes, report.unwrap_or_default())),
            ImportBatchCompletion::Cancelled => {
                let error = acacia_process_supervisor::check_cancellation("import project assets", None, &|| true)
                    .expect_err("cancellation was requested");
                Err(self
                    .catalog_failure(ImportFailureKind::Canceled, &error)
                    .with_process(error))
            }
        }
    }

    pub(super) fn import_batch_with_progress(
        &self,
        batch: ProjectImportBatch<'_>,
        cancellation: &ImportBatchCancellation,
        progress: &mut dyn FnMut(ImportBatchProgress),
    ) -> Result<ImportBatchCompletion, ImportFailure> {
        let (completion, _) = self.import_batch_with_progress_report(batch, cancellation, progress)?;
        Ok(completion)
    }

    fn import_batch_with_progress_report(
        &self,
        batch: ProjectImportBatch<'_>,
        cancellation: &ImportBatchCancellation,
        progress: &mut dyn FnMut(ImportBatchProgress),
    ) -> Result<(ImportBatchCompletion, Option<ImportReport>), ImportFailure> {
        std::thread::scope(|scope| {
            let (progress_sender, progress_receiver) = std::sync::mpsc::channel();
            let import = scope.spawn(move || {
                self.run_import_batch(batch, cancellation, &mut |event| {
                    progress_sender
                        .send(event)
                        .expect("the import progress receiver lives until the batch joins");
                })
            });
            let mut callback_panic = None;
            while let Ok(event) = progress_receiver.recv() {
                if callback_panic.is_some() {
                    continue;
                }
                if let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| progress(event))) {
                    cancellation.cancel();
                    callback_panic = Some(payload);
                }
            }
            let import_result = import.join();
            if let Some(payload) = callback_panic {
                std::panic::resume_unwind(payload);
            }
            match import_result {
                Ok(result) => result,
                Err(payload) => std::panic::resume_unwind(payload),
            }
        })
    }

    fn run_import_batch(
        &self,
        batch: ProjectImportBatch<'_>,
        cancellation: &ImportBatchCancellation,
        progress: &mut dyn FnMut(ImportBatchProgress),
    ) -> Result<(ImportBatchCompletion, Option<ImportReport>), ImportFailure> {
        let mut transaction = self.begin()?;
        let mut reporter = ImportBatchProgressReporter::new(cancellation, progress);
        let run = match batch {
            ProjectImportBatch::All => transaction.import_all_with_progress(&mut reporter)?,
            ProjectImportBatch::Files { paths, options } => {
                transaction.import_files_with_progress(paths, options, &mut reporter)?
            }
        };
        let ImportBatchRun::Completed(outcomes) = run else {
            return Ok((ImportBatchCompletion::Cancelled, None));
        };
        if reporter.is_cancelled() {
            return Ok((ImportBatchCompletion::Cancelled, None));
        }
        let total = outcomes.len();
        reporter.emit(ImportBatchProgress::Publishing {
            completed: total,
            total,
        });
        if reporter.is_cancelled() {
            return Ok((ImportBatchCompletion::Cancelled, None));
        }
        let base_generation_sha256 = transaction.base_generation_sha256().cloned();
        let (generation_sha256, outcomes, compiled_diagnostics, report) =
            match transaction.commit_batch(outcomes, cancellation) {
                Ok(committed) => committed,
                Err(failure) if cancellation.is_cancelled() || failure.kind() == ImportFailureKind::Canceled => {
                    return Ok((ImportBatchCompletion::Cancelled, None));
                }
                Err(failure) => return Err(failure),
            };
        reporter.emit(ImportBatchProgress::Published {
            completed: total,
            total,
            generation_sha256: generation_sha256.clone(),
        });
        Ok((
            ImportBatchCompletion::Published {
                outcomes,
                generation_sha256,
                base_generation_sha256,
                compiled_diagnostics,
            },
            Some(report),
        ))
    }
}

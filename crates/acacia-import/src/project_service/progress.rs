use std::path::PathBuf;

use acacia_import_protocol::ImportFailure;

use crate::pipeline::{
    ImportBatchCancellation, ImportBatchCompletion, ImportBatchProgress,
    ImportBatchProgressReporter, ImportBatchRun, ImportOptions,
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
    pub(super) fn import_batch_with_progress(
        &self,
        batch: ProjectImportBatch<'_>,
        cancellation: &ImportBatchCancellation,
        progress: &mut dyn FnMut(ImportBatchProgress),
    ) -> Result<ImportBatchCompletion, ImportFailure> {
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
                if let Err(payload) =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| progress(event)))
                {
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
    ) -> Result<ImportBatchCompletion, ImportFailure> {
        let mut transaction = self.begin()?;
        let mut reporter = ImportBatchProgressReporter::new(cancellation, progress);
        let run = match batch {
            ProjectImportBatch::All => transaction.import_all_with_progress(&mut reporter)?,
            ProjectImportBatch::Files { paths, options } => {
                transaction.import_files_with_progress(paths, options, &mut reporter)?
            }
        };
        let ImportBatchRun::Completed(outcomes) = run else {
            return Ok(ImportBatchCompletion::Cancelled);
        };
        if reporter.is_cancelled() {
            return Ok(ImportBatchCompletion::Cancelled);
        }
        let total = outcomes.len();
        reporter.emit(ImportBatchProgress::Publishing {
            completed: total,
            total,
        });
        if reporter.is_cancelled() {
            return Ok(ImportBatchCompletion::Cancelled);
        }
        let generation_sha256 = transaction.commit()?;
        reporter.emit(ImportBatchProgress::Published {
            completed: total,
            total,
            generation_sha256: generation_sha256.clone(),
        });
        Ok(ImportBatchCompletion::Published {
            outcomes,
            generation_sha256,
        })
    }
}

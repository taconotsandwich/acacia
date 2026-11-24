use acacia_editor::session::{
    EditorJobId, EditorJobKind, EditorJobOperation, EditorJobRequest, EditorRefreshHint,
    EditorSession,
};
use acacia_import::{ImportBatchCancellation, ImportOptions};

use super::events::asset_file_name;
use super::flight::ImportFlight;
use super::workers::spawn_import_worker;
use super::{ImportWatcher, record_refresh};

/// An import someone asked for, waiting for the watcher's one slot. Its job
/// exists from the moment it was asked for, so it can be followed and cancelled
/// while it waits.
pub(super) struct RequestedImport {
    job_id: EditorJobId,
    source: String,
    force: bool,
}

impl ImportWatcher {
    pub(crate) fn request_import(
        &mut self,
        session: &mut EditorSession,
        source: String,
        force: bool,
    ) -> EditorJobId {
        let job_id = session.enqueue_job_request(
            EditorJobRequest::new(
                EditorJobKind::ImportAssets,
                format!("Import {}", asset_file_name(&source)),
            )
            .with_operation(EditorJobOperation::Background),
        );
        record_refresh(&mut self.refresh_hints, &[EditorRefreshHint::Jobs]);
        self.requested_imports.push_back(RequestedImport {
            job_id,
            source,
            force,
        });
        job_id
    }

    /// Cancel an import still waiting for the slot. No worker is running it, so
    /// it ends here.
    pub(crate) fn cancel_requested_import(
        &mut self,
        session: &mut EditorSession,
        job_id: EditorJobId,
    ) -> bool {
        let Some(index) = self
            .requested_imports
            .iter()
            .position(|request| request.job_id == job_id)
        else {
            return false;
        };
        self.requested_imports.remove(index);
        session.cancel_job(job_id);
        true
    }

    pub(super) fn spawn_requested_import(&mut self) {
        let Some(request) = self.requested_imports.pop_front() else {
            return;
        };
        let cancel = ImportBatchCancellation::new();
        let batch = vec![request.source.clone()];
        let mut flight = ImportFlight::new(request.job_id, cancel.clone(), batch.clone());
        flight.requested = Some(request.source);
        self.in_flight = Some(flight);
        record_refresh(&mut self.refresh_hints, &[EditorRefreshHint::Jobs]);
        let worker = spawn_import_worker(
            self.tx.clone(),
            request.job_id,
            self.import_service.clone(),
            cancel,
            batch,
            ImportOptions {
                force: request.force,
            },
        );
        self.worker_threads.push(worker);
    }
}

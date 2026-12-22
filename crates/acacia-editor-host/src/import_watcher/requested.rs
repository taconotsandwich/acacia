use acacia_asset::FailedLoad;
use acacia_editor::session::{
    EditorJobId, EditorJobKind, EditorJobOperation, EditorJobRequest, EditorRefreshHint, EditorSession,
};
use acacia_import::{ImportBatchCancellation, ImportOptions};

use super::events::import_label;
use super::flight::ImportFlight;
use super::workers::{spawn_failed_load_retry, spawn_import_worker};
use super::{ImportWatcher, record_refresh};

/// An import someone asked for, waiting for the watcher's one slot. Its job
/// exists from the moment it was asked for, so it can be followed and cancelled
/// while it waits.
pub(super) struct RequestedImport {
    job_id: EditorJobId,
    work: RequestedWork,
}

/// What a requested import asks of the import service.
enum RequestedWork {
    /// Import `sources` in one batch, from scratch when `force` holds.
    Sources { sources: Vec<String>, force: bool },
    /// Clear the import cache entry behind a published output that failed to
    /// load and import its source again.
    FailedLoad(FailedLoad),
}

impl ImportWatcher {
    pub(crate) fn request_import(
        &mut self,
        session: &mut EditorSession,
        sources: Vec<String>,
        force: bool,
    ) -> EditorJobId {
        let label = import_label("Import", &sources);
        self.enqueue_requested(session, label, RequestedWork::Sources { sources, force })
    }

    /// Ask for the published output `failed` names to be imported again from
    /// source, through `ProjectImportService::retry_failed_load`, and answer
    /// the job that does it. An object asked for before in this session gets
    /// no job: a consumer that fails to load it again on every pass asks once.
    pub(crate) fn request_failed_load_retry(
        &mut self,
        session: &mut EditorSession,
        failed: FailedLoad,
    ) -> Option<EditorJobId> {
        if !self.failed_loads_asked.insert(failed.object_sha256.clone()) {
            return None;
        }
        let label = format!("Import asset {} again from source", failed.asset_id);
        Some(self.enqueue_requested(session, label, RequestedWork::FailedLoad(failed)))
    }

    fn enqueue_requested(&mut self, session: &mut EditorSession, label: String, work: RequestedWork) -> EditorJobId {
        let job_id = session.enqueue_job_request(
            EditorJobRequest::new(EditorJobKind::ImportAssets, label).with_operation(EditorJobOperation::Background),
        );
        record_refresh(&mut self.refresh_hints, &[EditorRefreshHint::Jobs]);
        self.requested_imports.push_back(RequestedImport { job_id, work });
        job_id
    }

    /// Cancel an import still waiting for the slot. No worker is running it, so
    /// it ends here.
    pub(crate) fn cancel_requested_import(&mut self, session: &mut EditorSession, job_id: EditorJobId) -> bool {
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
        let Some(RequestedImport { job_id, work }) = self.requested_imports.pop_front() else {
            return;
        };
        let cancel = ImportBatchCancellation::new();
        let worker = match work {
            RequestedWork::Sources { sources, force } => {
                let mut flight = ImportFlight::new(job_id, cancel.clone(), sources.clone());
                flight.requested = Some(sources.clone());
                self.in_flight = Some(flight);
                spawn_import_worker(
                    self.tx.clone(),
                    job_id,
                    self.import_service.clone(),
                    cancel,
                    sources,
                    ImportOptions { force },
                )
            }
            RequestedWork::FailedLoad(failed) => {
                self.in_flight = Some(ImportFlight::new(job_id, cancel, Vec::new()));
                spawn_failed_load_retry(self.tx.clone(), job_id, self.import_service.clone(), failed)
            }
        };
        record_refresh(&mut self.refresh_hints, &[EditorRefreshHint::Jobs]);
        self.worker_threads.push(worker);
    }
}

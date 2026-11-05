use std::collections::BTreeSet;

use acacia_editor::session::EditorJobId;
use acacia_import::ImportBatchCancellation;

pub(super) struct ImportFlight {
    pub(super) job_id: EditorJobId,
    pub(super) cancel: ImportBatchCancellation,
    pub(super) batch: Vec<String>,
    /// The source someone asked to have imported, when a saved file did not
    /// start this.
    pub(super) requested: Option<String>,
    unavailable_sources: BTreeSet<String>,
    unavailable_prefixes: BTreeSet<String>,
    available_sources: BTreeSet<String>,
}

impl ImportFlight {
    pub(super) fn new(
        job_id: EditorJobId,
        cancel: ImportBatchCancellation,
        mut batch: Vec<String>,
    ) -> Self {
        batch.sort();
        batch.dedup();
        Self {
            job_id,
            cancel,
            batch,
            requested: None,
            unavailable_sources: BTreeSet::new(),
            unavailable_prefixes: BTreeSet::new(),
            available_sources: BTreeSet::new(),
        }
    }

    pub(super) fn matches(&self, job_id: EditorJobId) -> bool {
        self.job_id == job_id
    }

    pub(super) fn request_cancel(&self, job_id: EditorJobId) -> bool {
        if !self.matches(job_id) {
            return false;
        }
        self.cancel.cancel();
        true
    }

    pub(super) fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    pub(super) fn retain_expanded_sources(&mut self, source_paths: &[String]) {
        for source in source_paths {
            self.batch.push(source.clone());
            if self.available_sources.contains(source) {
                self.unavailable_sources.remove(source);
            } else if self
                .unavailable_prefixes
                .iter()
                .any(|prefix| super::pending::import_path_matches(source, prefix))
            {
                self.unavailable_sources.insert(source.clone());
            }
        }
        self.batch.sort();
        self.batch.dedup();
    }

    pub(super) fn mark_unavailable(&mut self, path: &str) {
        self.available_sources
            .retain(|source| !super::pending::import_path_matches(source, path));
        self.unavailable_prefixes.insert(path.to_string());
        self.unavailable_sources.extend(
            self.batch
                .iter()
                .filter(|source| super::pending::import_path_matches(source, path))
                .cloned(),
        );
    }

    pub(super) fn mark_available(&mut self, path: &str) {
        self.available_sources.insert(path.to_string());
        self.unavailable_sources.remove(path);
    }

    pub(super) fn into_retry_batch(self) -> ImportRetryBatch {
        ImportRetryBatch {
            paths: self.batch,
            unavailable: self.unavailable_sources.into_iter().collect(),
        }
    }
}

pub(super) struct ImportRetryBatch {
    pub(super) paths: Vec<String>,
    pub(super) unavailable: Vec<String>,
}

//! Background auto-import watcher for project assets.
//!
//! Settled filesystem events are queued into one selected-source batch.
//! The project import service expands that batch through its dependency DAG,
//! schedules importer actions, and publishes one atomic generation. One batch
//! coordinator remains in flight while later events stay queued.

use std::collections::{BTreeSet, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Weak, atomic::AtomicBool};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const MANIFEST_RETRY_DELAY: Duration = Duration::from_millis(200);
const MAX_MANIFEST_RETRIES: u8 = 5;

use acacia_editor::project;
use acacia_editor::session::EditorSession;
use acacia_editor::session::{EditorCommandErrorKind, EditorJobId, EditorJobKind, EditorJobStatus, EditorRefreshHint};
use acacia_editor::state::{ConsoleEntry, ConsoleLevel};
use acacia_import::{
    AssetWatcher, ImportBatchCancellation, ImportBatchCompletion, ImportBatchProgress, ImportOptions,
    ProjectImportService,
};
use acacia_project::ignore::ProjectIgnore;

mod build;
pub use build::build_import_watcher;
mod build_handoff;
pub(crate) use build_handoff::{BuildImportHandoff, WAITING_FOR_IMPORTS};
mod events;
use events::*;
mod asset_changes;
use asset_changes::import_outcome_changes;
#[cfg(test)]
use asset_changes::imported_asset_changes;
pub use asset_changes::{AssetChangeEvent, ImportedAssetActionTracker, ImportedAssetChanges};
mod flight;
use flight::ImportFlight;
mod progress;
use progress::{PendingJobProgress, flush_pending_progress, import_progress_update, job_progress_percent, job_status};
mod queue;
use queue::{apply_direct_import_event, note_importable_target, retain_importable_queued_paths};
mod requested;
use requested::RequestedImport;
mod pending;
mod reconciliation;
mod settled;
use pending::*;
mod filesystem;
pub(crate) mod script_refresh;
pub(crate) use script_refresh::ScriptRefresh;
mod terminal;
use terminal::{
    BackgroundImportResult, BackgroundWorkerFailure, apply_background_import_failure, apply_background_import_terminal,
};
mod workers;
use workers::{cancel_and_join_threads, reap_finished_threads, spawn_dependency_index_refresh, spawn_import_worker};

/// Owns the OS watch, the pending source set, the single in-flight slot, and the
/// worker channel. The background-work coordinator drives it once per UI tick
/// via [`ImportWatcher::tick`].
pub struct ImportWatcher {
    refresh_hints: Vec<EditorRefreshHint>,
    watcher: AssetWatcher,
    /// What the OS watch wakes when a change has settled, kept for the watch
    /// a reconciliation replaces it with.
    waker: Option<std::task::Waker>,
    /// The project directory (== `EditorSession::project_path`), used to resolve
    /// relative paths for the worker.
    project_dir: PathBuf,
    /// The canonical `<project>/assets` directory, used to strip event prefixes.
    watch_root: PathBuf,
    package_manifest: PackageManifest,
    importable_exts: HashSet<String>,
    dependency_index: ImportDependencyIndex,
    deferred_dependency_events: DeferredDependencyEvents,
    pending_imports: PendingImports,
    requested_imports: VecDeque<RequestedImport>,
    /// Every published object a failed load asked to import again, so a
    /// consumer that keeps failing to load one asks the service once.
    failed_loads_asked: HashSet<acacia_asset::Sha256Digest>,
    reconciliation: PendingReconciliation,
    known_paths: BTreeSet<String>,
    held_retries: HeldImportRetries,
    import_service: ProjectImportService,
    tx: std::sync::mpsc::Sender<ImportWorkerMessage>,
    rx: std::sync::mpsc::Receiver<ImportWorkerMessage>,
    in_flight: Option<ImportFlight>,
    dependency_index_retry_in_flight: bool,
    worker_threads: Vec<JoinHandle<()>>,
    build_handoff: Option<Weak<AtomicBool>>,
    handoff_changes: ImportedAssetChanges,
    manifest_dirty: bool,
    manifest_retry_at: Option<Instant>,
    manifest_retries: u8,
    project_ignore: ProjectIgnore,
    ignore_dirty: bool,
}

impl ImportWatcher {
    fn new(
        project_dir: PathBuf,
        package_manifest: PackageManifest,
        importable_exts: Vec<String>,
        dependency_index: ImportDependencyIndex,
        import_service: ProjectImportService,
    ) -> Result<Self, String> {
        let assets_dir = project_dir.join("assets");
        // Canonicalize so the paths the OS watch reports (already canonical on
        // macOS FSEvents) share the prefix we strip against.
        let watch_root = std::fs::canonicalize(&assets_dir).unwrap_or(assets_dir);
        let watcher = AssetWatcher::new(&watch_root).map_err(|err| err.to_string())?;
        let project_ignore = ProjectIgnore::load(&project_dir).unwrap_or_else(|error| {
            eprintln!("acacia-editor-host: invalid .acaciaignore: {error}");
            ProjectIgnore::empty(&project_dir)
        });
        let (tx, rx) = std::sync::mpsc::channel();
        Ok(Self {
            refresh_hints: Vec::new(),
            watcher,
            waker: None,
            project_dir,
            watch_root,
            package_manifest,
            importable_exts: importable_exts.into_iter().collect(),
            dependency_index,
            deferred_dependency_events: DeferredDependencyEvents::default(),
            pending_imports: PendingImports::default(),
            requested_imports: VecDeque::new(),
            failed_loads_asked: HashSet::new(),
            reconciliation: PendingReconciliation::default(),
            known_paths: BTreeSet::new(),
            held_retries: HeldImportRetries::default(),
            import_service,
            tx,
            rx,
            in_flight: None,
            dependency_index_retry_in_flight: false,
            worker_threads: Vec::new(),
            build_handoff: None,
            handoff_changes: ImportedAssetChanges::default(),
            manifest_dirty: false,
            manifest_retry_at: None,
            manifest_retries: 0,
            project_ignore,
            ignore_dirty: false,
        })
    }

    pub(crate) fn note_manifest_changed(&mut self) {
        self.manifest_dirty = true;
        self.manifest_retry_at = None;
        self.manifest_retries = 0;
    }

    pub(crate) fn note_ignore_changed(&mut self) {
        self.ignore_dirty = true;
    }

    pub(crate) fn due(&self, now: Instant) -> Option<Instant> {
        if self.immediate_work() {
            return Some(now);
        }
        let pending = self.pending_imports.due(now);
        let manifest = self.manifest_dirty.then(|| self.manifest_retry_at.unwrap_or(now));
        crate::background_work::sooner(pending, manifest)
    }

    fn immediate_work(&self) -> bool {
        self.in_flight.is_some()
            || self.dependency_index_retry_in_flight
            || self.reconciliation.is_pending()
            || self.ignore_dirty
            || !self.requested_imports.is_empty()
            || !self.handoff_changes.is_empty()
            || self
                .build_handoff
                .as_ref()
                .is_some_and(|ready| ready.strong_count() > 0)
    }

    /// Drive one tick at `now`: absorb events, resolve completed workers, and
    /// spawn the next batch once the slot is free and the queue went quiet.
    pub fn tick(&mut self, session: &mut EditorSession, now: Instant) -> ImportWatchUpdate {
        reap_finished_threads(&mut self.worker_threads);
        let mut changes = std::mem::take(&mut self.handoff_changes);
        changes.extend(self.drain_worker_messages(session));
        if self.handoff_to_build() {
            return ImportWatchUpdate {
                changes,
                refresh_hints: std::mem::take(&mut self.refresh_hints),
                ..ImportWatchUpdate::default()
            };
        }
        let packages_changed = self.refresh_package_importers(session, now);
        self.refresh_project_ignore(session);
        let (observed_paths, rescan) = self.drain_fs_events(session);
        self.refresh_project_ignore(session);
        self.reconcile_filesystem(session);
        self.retain_claimed_paths();
        let busy =
            self.in_flight.is_some() || self.dependency_index_retry_in_flight || self.reconciliation.is_pending();
        if !busy {
            self.spawn_requested_import();
        }
        if let Some(batch) = self.pending_imports.next_batch(busy || self.in_flight.is_some(), now) {
            let batch = self.held_retries.merge_if_intersects(batch);
            if !batch.is_empty() {
                self.spawn_batch(session, batch);
            }
        }
        ImportWatchUpdate {
            changes,
            refresh_hints: std::mem::take(&mut self.refresh_hints),
            packages_changed,
            observed_paths,
            rescan,
        }
    }

    /// Follow an edited `<name>.acaprj`: reload the importers it names, and
    /// say whether the engine packages it enables changed. A check skipped
    /// during an import stays owed, and a manifest that cannot be read yet
    /// schedules a bounded retry.
    fn refresh_package_importers(&mut self, session: &mut EditorSession, now: Instant) -> bool {
        if !self.manifest_dirty
            || self.in_flight.is_some()
            || self.dependency_index_retry_in_flight
            || self.manifest_retry_at.is_some_and(|retry_at| now < retry_at)
        {
            return false;
        }
        self.manifest_retry_at = None;
        let change = match package_manifest_change(&self.project_dir, &mut self.package_manifest) {
            Ok(Some(change)) => {
                self.manifest_dirty = false;
                self.manifest_retries = 0;
                change
            }
            Ok(None) => {
                self.manifest_dirty = false;
                self.manifest_retries = 0;
                return false;
            }
            Err(error) => {
                eprintln!("acacia-editor-host: auto-import importer reload failed: {error}");
                if self.manifest_retries < MAX_MANIFEST_RETRIES {
                    self.manifest_retries += 1;
                    self.manifest_retry_at = Some(now + MANIFEST_RETRY_DELAY);
                } else {
                    self.manifest_dirty = false;
                    self.manifest_retries = 0;
                }
                return false;
            }
        };
        match reload_importable_extensions(&self.import_service) {
            Ok(importable_exts) => self.apply_importable_extensions(importable_exts),
            Err(error) => {
                // The session lists the importers of this same service, which
                // now has none.
                record_refresh(&mut self.refresh_hints, &[EditorRefreshHint::Assets]);
                record_console(
                    session,
                    &mut self.refresh_hints,
                    ConsoleEntry::error(format!("Importers could not reload: {error}"), "assets"),
                );
            }
        }
        change.packages_changed
    }

    /// Follow an edited `.acaciaignore`: reload the project rules, drop newly
    /// ignored queued paths, and request a filesystem reconciliation so newly
    /// ignored assets leave the list and newly allowed ones import.
    fn refresh_project_ignore(&mut self, session: &mut EditorSession) {
        if !self.ignore_dirty || self.in_flight.is_some() || self.dependency_index_retry_in_flight {
            return;
        }
        self.ignore_dirty = false;
        match ProjectIgnore::load(&self.project_dir) {
            Ok(ignore) => {
                self.project_ignore = ignore;
                let ignore = &self.project_ignore;
                self.pending_imports
                    .retain(|path| !ignore.is_ignored_relative(path, false));
                self.held_retries
                    .retain(|path| !ignore.is_ignored_relative(path, false));
                self.reconciliation.request();
            }
            Err(error) => {
                record_console(
                    session,
                    &mut self.refresh_hints,
                    ConsoleEntry::error(format!("Could not reload .acaciaignore: {error}"), "assets"),
                );
            }
        }
    }

    fn apply_importable_extensions(&mut self, importable_exts: HashSet<String>) {
        // The session lists the importers of this same service.
        record_refresh(&mut self.refresh_hints, &[EditorRefreshHint::Assets]);
        self.importable_exts = importable_exts;
        retain_importable_queued_paths(&mut self.pending_imports, &mut self.held_retries, &self.importable_exts);
        self.retain_claimed_paths();
        match project::project_import_dependency_index(&self.import_service) {
            Ok(index) => self.dependency_index = index,
            Err(_) => {
                self.dependency_index.clear();
                self.spawn_dependency_index_retry();
            }
        }
    }

    fn spawn_batch(&mut self, session: &mut EditorSession, batch: Vec<String>) {
        let job_id = {
            let session = &mut *session;
            session.enqueue_job(EditorJobKind::ImportAssets, import_label("Auto-import", &batch))
        };
        let cancel = ImportBatchCancellation::new();
        self.in_flight = Some(ImportFlight::new(job_id, cancel.clone(), batch.clone()));
        record_refresh(&mut self.refresh_hints, &[EditorRefreshHint::Jobs]);
        let worker = spawn_import_worker(
            self.tx.clone(),
            job_id,
            self.import_service.clone(),
            cancel,
            batch,
            ImportOptions::default(),
        );
        self.worker_threads.push(worker);
    }

    pub fn request_cancel(&mut self, job_id: EditorJobId) -> bool {
        self.in_flight
            .as_ref()
            .is_some_and(|flight| flight.request_cancel(job_id))
    }

    /// Wake `waker` when a watched change has settled, so the tick that
    /// drains it comes for it and not on a timer.
    pub(crate) fn set_waker(&mut self, waker: std::task::Waker) {
        self.watcher.set_waker(waker.clone());
        self.waker = Some(waker);
    }

    /// Whether an import is under way, or one waits for a tick to start it
    /// or to hand its result over.
    #[cfg(test)]
    pub(crate) fn has_work(&self) -> bool {
        self.immediate_work() || self.pending_imports.has_pending()
    }

    fn owns_flight(&self, job_id: EditorJobId) -> bool {
        self.in_flight.as_ref().is_some_and(|flight| flight.matches(job_id))
    }

    fn flight_cancelled(&self, job_id: EditorJobId) -> bool {
        self.in_flight
            .as_ref()
            .filter(|flight| flight.matches(job_id))
            .is_some_and(ImportFlight::is_cancelled)
    }

    fn finish_flight(&mut self, job_id: EditorJobId) -> Option<ImportFlight> {
        if !self.owns_flight(job_id) {
            return None;
        }
        self.in_flight.take()
    }

    fn finish_failed_import(
        &mut self,
        session: &mut EditorSession,
        job_id: EditorJobId,
        failure: BackgroundWorkerFailure,
    ) -> bool {
        let Some(flight) = self.finish_flight(job_id) else {
            return false;
        };
        let effect = apply_background_import_failure(session, flight, failure);
        if let Some(batch) = effect.retry_batch {
            self.held_retries.hold_with_unavailable(batch.paths, batch.unavailable);
        }
        record_refresh(&mut self.refresh_hints, &effect.refresh_hints);
        true
    }

    fn drain_worker_messages(&mut self, session: &mut EditorSession) -> ImportedAssetChanges {
        let mut changes = ImportedAssetChanges::default();
        let mut pending_progress: Option<PendingJobProgress> = None;
        let mut jobs_dirty = false;
        let mut jobs_synced = false;
        while let Ok(message) = self.rx.try_recv() {
            match message {
                ImportWorkerMessage::Started { job_id, count } => {
                    if !self.owns_flight(job_id)
                        || self.flight_cancelled(job_id)
                        || job_status(session, job_id) == Some(EditorJobStatus::Cancelled)
                    {
                        continue;
                    }
                    {
                        let session = &mut *session;
                        session.start_job(job_id);
                    }
                    jobs_dirty = true;
                    let verb = if self.in_flight.as_ref().is_some_and(|flight| flight.requested.is_some()) {
                        "Importing"
                    } else {
                        "Auto-importing"
                    };
                    record_console(
                        session,
                        &mut self.refresh_hints,
                        ConsoleEntry::info(format!("{verb} {count} asset(s) in the background."), "assets"),
                    );
                }
                ImportWorkerMessage::Progress { job_id, progress } => {
                    if let ImportBatchProgress::PlanExpanded { source_paths } = &progress
                        && let Some(flight) = self.in_flight.as_mut().filter(|flight| flight.matches(job_id))
                    {
                        flight.retain_expanded_sources(source_paths);
                    }
                    if !self.owns_flight(job_id)
                        || self.flight_cancelled(job_id)
                        || job_status(session, job_id) != Some(EditorJobStatus::Running)
                    {
                        continue;
                    }
                    let current_percent = pending_progress
                        .as_ref()
                        .filter(|pending| pending.job_id == job_id)
                        .map(|pending| pending.progress_percent)
                        .unwrap_or_else(|| job_progress_percent(session, job_id));
                    pending_progress = Some(import_progress_update(job_id, progress, current_percent));
                }
                ImportWorkerMessage::Completed {
                    job_id,
                    completion,
                    dependency_index,
                } => {
                    jobs_dirty |= flush_pending_progress(session, &mut pending_progress);
                    let Some(flight) = self.finish_flight(job_id) else {
                        continue;
                    };
                    match (completion, dependency_index) {
                        (
                            ImportBatchCompletion::Published {
                                outcomes,
                                generation_sha256,
                                base_generation_sha256,
                                compiled_diagnostics,
                            },
                            Some(dependency_index),
                        ) => {
                            match apply_dependency_index_refresh(
                                &mut self.dependency_index,
                                &mut self.deferred_dependency_events,
                                dependency_index,
                            ) {
                                Ok(targets) => {
                                    for target in targets {
                                        if !self.project_ignore.is_ignored_relative(&target, false)
                                            && self.project_dir.join(&target).is_file()
                                        {
                                            note_importable_target(
                                                &mut self.pending_imports,
                                                &target,
                                                &self.importable_exts,
                                            );
                                        }
                                    }
                                }
                                Err(error) => {
                                    record_console(
                                        session,
                                        &mut self.refresh_hints,
                                        ConsoleEntry::warn(
                                            format!("Auto-import dependency tracking refresh failed: {error}"),
                                            "assets",
                                        ),
                                    );
                                    self.spawn_dependency_index_retry();
                                }
                            }
                            let mut diagnostics_changed = false;
                            let apply = {
                                let session = &mut *session;
                                // An import someone asked for is one undo step.
                                let apply = match flight.requested.as_deref() {
                                    Some(sources) => session.apply_requested_import(
                                        sources,
                                        &outcomes,
                                        &generation_sha256,
                                        base_generation_sha256.as_ref(),
                                    ),
                                    None => session.apply_background_import(&outcomes, &generation_sha256),
                                };
                                if apply.is_success() {
                                    session.clear_import_diagnostics_for_sources(&flight.batch);
                                    diagnostics_changed =
                                        session.sync_compiled_asset_diagnostics(&compiled_diagnostics);
                                }
                                apply
                            };
                            let mut effect = apply_background_import_terminal(
                                session,
                                flight,
                                BackgroundImportResult::Published {
                                    outcomes: &outcomes,
                                    apply,
                                },
                            );
                            if diagnostics_changed || !compiled_diagnostics.is_empty() {
                                record_refresh(
                                    &mut effect.refresh_hints,
                                    &[EditorRefreshHint::Inspector, EditorRefreshHint::Console],
                                );
                            }
                            changes.extend(effect.changes);
                            if let Some(batch) = effect.retry_batch {
                                self.held_retries.hold_with_unavailable(batch.paths, batch.unavailable);
                            }
                            record_refresh(&mut self.refresh_hints, &effect.refresh_hints);
                            jobs_dirty = true;
                            jobs_synced = true;
                        }
                        (ImportBatchCompletion::Cancelled, None) => {
                            let effect =
                                apply_background_import_terminal(session, flight, BackgroundImportResult::Cancelled);
                            if let Some(batch) = effect.retry_batch {
                                self.held_retries.hold_with_unavailable(batch.paths, batch.unavailable);
                            }
                            jobs_dirty = true;
                            record_refresh(&mut self.refresh_hints, &effect.refresh_hints);
                            jobs_synced = true;
                        }
                        _ => unreachable!("atomic import completion and dependency refresh must agree"),
                    }
                }
                ImportWorkerMessage::ImportFailed { job_id, failure } => {
                    jobs_dirty |= flush_pending_progress(session, &mut pending_progress);
                    let completed =
                        self.finish_failed_import(session, job_id, BackgroundWorkerFailure::Import(failure));
                    jobs_dirty |= completed;
                    jobs_synced |= completed;
                }
                ImportWorkerMessage::FailedLoadSettled { job_id, entry } => {
                    jobs_dirty |= flush_pending_progress(session, &mut pending_progress);
                    let Some(flight) = self.finish_flight(job_id) else {
                        continue;
                    };
                    if entry.level == ConsoleLevel::Error {
                        session.fail_job(flight.job_id, EditorCommandErrorKind::Asset, entry.message.clone());
                    } else {
                        session.complete_job(flight.job_id, entry.message.clone());
                    }
                    record_console(session, &mut self.refresh_hints, entry);
                    record_refresh(&mut self.refresh_hints, &[EditorRefreshHint::Jobs]);
                    jobs_dirty = true;
                    jobs_synced = true;
                }
                ImportWorkerMessage::WorkerFailed { job_id, error } => {
                    jobs_dirty |= flush_pending_progress(session, &mut pending_progress);
                    let completed =
                        self.finish_failed_import(session, job_id, BackgroundWorkerFailure::Infrastructure(error));
                    jobs_dirty |= completed;
                    jobs_synced |= completed;
                }
                ImportWorkerMessage::DependencyIndexRefreshed { dependency_index } => {
                    self.dependency_index_retry_in_flight = false;
                    match apply_dependency_index_refresh(
                        &mut self.dependency_index,
                        &mut self.deferred_dependency_events,
                        dependency_index,
                    ) {
                        Ok(targets) => {
                            for target in targets {
                                if !self.project_ignore.is_ignored_relative(&target, false)
                                    && self.project_dir.join(&target).is_file()
                                {
                                    note_importable_target(&mut self.pending_imports, &target, &self.importable_exts);
                                }
                            }
                        }
                        Err(error) => {
                            record_console(
                                session,
                                &mut self.refresh_hints,
                                ConsoleEntry::warn(
                                    format!("Auto-import dependency tracking retry failed: {error}"),
                                    "assets",
                                ),
                            );
                            record_refresh(&mut self.refresh_hints, &[EditorRefreshHint::Console]);
                        }
                    }
                }
            }
        }
        jobs_dirty |= flush_pending_progress(session, &mut pending_progress);
        if jobs_dirty && !jobs_synced {
            record_refresh(&mut self.refresh_hints, &[EditorRefreshHint::Jobs]);
        }
        changes
    }

    fn spawn_dependency_index_retry(&mut self) {
        if self.dependency_index_retry_in_flight {
            return;
        }
        self.dependency_index_retry_in_flight = true;
        let worker = spawn_dependency_index_refresh(self.tx.clone(), self.import_service.clone());
        self.worker_threads.push(worker);
    }

    pub fn shutdown(&mut self) {
        cancel_and_join_threads(&mut self.in_flight, &mut self.worker_threads);
        self.requested_imports.clear();
        self.dependency_index_retry_in_flight = false;
        self.manifest_dirty = false;
        self.manifest_retry_at = None;
        self.manifest_retries = 0;
        self.ignore_dirty = false;
    }
}

impl Drop for ImportWatcher {
    fn drop(&mut self) {
        self.shutdown();
    }
}
#[cfg(test)]
#[path = "tests/import_watcher/atomic_batch_tests/mod.rs"]
mod atomic_batch_tests;
#[cfg(any(test, feature = "test-support"))]
pub mod fixture;
#[cfg(test)]
#[path = "tests/import_watcher/package_reload_tests/mod.rs"]
mod package_reload_tests;
#[cfg(all(test, feature = "import-worker-fixtures"))]
#[path = "tests/import_watcher/project_materials_tests.rs"]
mod project_materials_tests;
#[cfg(test)]
#[path = "tests/import_watcher/queue_tests/mod.rs"]
mod queue_tests;
#[cfg(all(test, feature = "import-worker-fixtures"))]
#[path = "tests/import_watcher/shader_bursts.rs"]
mod shader_bursts;
#[cfg(test)]
#[path = "tests/import_watcher/test_support/mod.rs"]
mod test_support;
#[cfg(test)]
#[path = "tests/import_watcher/mod.rs"]
mod tests;

#[derive(Default)]
pub struct ImportWatchUpdate {
    pub changes: ImportedAssetChanges,
    pub refresh_hints: Vec<EditorRefreshHint>,
    /// The engine packages `<name>.acaprj` enables changed this tick.
    pub packages_changed: bool,
    pub(crate) observed_paths: Vec<String>,
    pub(crate) rescan: bool,
}

fn record_console(session: &mut EditorSession, hints: &mut Vec<EditorRefreshHint>, entry: ConsoleEntry) {
    session.push_console_entry(entry);
    record_refresh(hints, &[EditorRefreshHint::Console]);
}

fn record_refresh(pending: &mut Vec<EditorRefreshHint>, hints: &[EditorRefreshHint]) {
    for hint in hints {
        if !pending.contains(hint) {
            pending.push(hint.clone());
        }
    }
}

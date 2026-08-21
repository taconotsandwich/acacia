//! Background auto-import watcher for project assets.
//!
//! Settled filesystem events are debounced into one selected-source batch.
//! The project import service expands that batch through its dependency DAG,
//! schedules importer actions, and publishes one atomic generation. One batch
//! coordinator remains in flight while later events stay queued.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use std::cell::RefCell;

use acacia_editor::project;
use acacia_editor::session::EditorSession;
use acacia_editor::session::{EditorJobId, EditorJobKind, EditorJobStatus, EditorRefreshHint};
use acacia_editor::state::ConsoleEntry;
use acacia_import::{
    AssetWatcher, ImportBatchCancellation, ImportBatchCompletion, ImportBatchProgress,
    ProjectImportService, WatchEvent,
};

use crate::thumbnails::ThumbnailCache;
use crate::MainWindow;

use super::super::console::push_console_entry_synced;
use super::super::floating_windows::FloatingWindows;
use super::super::surface_sync::sync_hints_surfaces;

/// Per-path quiescence window: a path must see no new event for this long before
/// it is imported. Middle of the plan's 300-500ms range: long enough to collapse
/// a multi-file export burst into one cycle, short enough to feel immediate.
const DEBOUNCE_WINDOW: Duration = Duration::from_millis(400);

mod build;
pub(super) use build::build_import_watcher;
pub(super) mod events;
use events::*;
mod flight;
use flight::ImportFlight;
mod progress;
use progress::{
    flush_pending_progress, import_progress_update, job_progress_percent, job_status,
    PendingJobProgress,
};
mod queue;
use queue::{apply_direct_import_event, note_importable_target, retain_importable_queued_paths};
mod terminal;
use terminal::{
    apply_background_import_failure, apply_background_import_terminal, BackgroundImportResult,
    BackgroundWorkerFailure,
};
mod workers;
use workers::{
    cancel_and_join_threads, reap_finished_threads, spawn_dependency_index_refresh,
    spawn_import_worker,
};

/// Owns the OS watch, the debounce map, the single in-flight slot, and the
/// worker channel. The background-work coordinator drives it once per UI tick
/// via [`ImportWatcher::tick`].
pub(super) struct ImportWatcher {
    watcher: AssetWatcher,
    /// The project directory (== `EditorSession::project_path`), used to resolve
    /// relative paths for the worker.
    project_dir: PathBuf,
    /// The canonical `<project>/assets` directory, used to strip event prefixes.
    watch_root: PathBuf,
    package_manifest_bytes: Vec<u8>,
    importable_exts: HashSet<String>,
    dependency_index: ImportDependencyIndex,
    deferred_dependency_events: DeferredDependencyEvents,
    debouncer: ImportDebouncer,
    held_retries: HeldImportRetries,
    import_service: ProjectImportService,
    tx: std::sync::mpsc::Sender<ImportWorkerMessage>,
    rx: std::sync::mpsc::Receiver<ImportWorkerMessage>,
    in_flight: Option<ImportFlight>,
    dependency_index_retry_in_flight: bool,
    worker_threads: Vec<JoinHandle<()>>,
}

impl ImportWatcher {
    fn new(
        project_dir: PathBuf,
        package_manifest_bytes: Vec<u8>,
        importable_exts: Vec<String>,
        dependency_index: ImportDependencyIndex,
        import_service: ProjectImportService,
    ) -> Result<Self, String> {
        let assets_dir = project_dir.join("assets");
        // Canonicalize so the paths the OS watch reports (already canonical on
        // macOS FSEvents) share the prefix we strip against.
        let watch_root = std::fs::canonicalize(&assets_dir).unwrap_or(assets_dir);
        let watcher = AssetWatcher::new(&watch_root).map_err(|err| err.to_string())?;
        let (tx, rx) = std::sync::mpsc::channel();
        Ok(Self {
            watcher,
            project_dir,
            watch_root,
            package_manifest_bytes,
            importable_exts: importable_exts.into_iter().collect(),
            dependency_index,
            deferred_dependency_events: DeferredDependencyEvents::default(),
            debouncer: ImportDebouncer::new(DEBOUNCE_WINDOW),
            held_retries: HeldImportRetries::default(),
            import_service,
            tx,
            rx,
            in_flight: None,
            dependency_index_retry_in_flight: false,
            worker_threads: Vec::new(),
        })
    }

    /// Convert an absolute event path to a project-relative `assets/...` path.
    fn relative_asset_path(&self, absolute: &Path) -> Option<String> {
        let stripped = absolute.strip_prefix(&self.watch_root).ok()?;
        let rel = stripped.to_string_lossy().replace('\\', "/");
        if rel.is_empty() {
            return None;
        }
        Some(format!("assets/{rel}"))
    }

    /// Drive one tick: absorb events, resolve completed workers, and spawn the
    /// next batch when the slot is free.
    pub(super) fn tick(
        &mut self,
        window: &MainWindow,
        session: &Rc<RefCell<EditorSession>>,
        floating_windows: &FloatingWindows,
        thumbnails: &ThumbnailCache,
    ) -> ImportedAssetChanges {
        let now = Instant::now();
        reap_finished_threads(&mut self.worker_threads);
        let changes =
            self.drain_worker_messages(window, session, floating_windows, thumbnails, now);
        self.refresh_package_importers();
        self.drain_fs_events(now);
        if let Some(batch) = self.debouncer.next_batch(
            now,
            self.in_flight.is_some() || self.dependency_index_retry_in_flight,
        ) {
            let batch = self.held_retries.merge_if_intersects(batch);
            if !batch.is_empty() {
                self.spawn_batch(window, session, floating_windows, thumbnails, batch);
            }
        }
        changes
    }

    fn refresh_package_importers(&mut self) {
        if self.in_flight.is_some() || self.dependency_index_retry_in_flight {
            return;
        }
        let changed = match importable_extensions_if_packages_changed(
            &self.import_service,
            &self.project_dir,
            &mut self.package_manifest_bytes,
        ) {
            Ok(changed) => changed,
            Err(error) => {
                eprintln!("acacia-editor-shell: auto-import importer reload failed: {error}");
                return;
            }
        };
        let Some(importable_exts) = changed else {
            return;
        };
        self.importable_exts = importable_exts;
        retain_importable_queued_paths(
            &mut self.debouncer,
            &mut self.held_retries,
            &self.importable_exts,
        );
        match project::project_import_dependency_index(&self.import_service) {
            Ok(index) => self.dependency_index = index,
            Err(_) => {
                self.dependency_index.clear();
                self.spawn_dependency_index_retry();
            }
        }
    }

    fn drain_fs_events(&mut self, now: Instant) {
        let mut observed_paths = BTreeSet::new();
        let mut direct_targets = BTreeSet::new();
        for event in self.watcher.drain() {
            let (path, state) = match event {
                WatchEvent::Created(path) | WatchEvent::Modified(path) => {
                    (path, EventState::Present)
                }
                WatchEvent::Removed(path) => (path, EventState::Removed),
            };
            let Some(rel) = self.relative_asset_path(&path) else {
                continue;
            };
            if is_ignored_path(&rel) {
                continue;
            }
            observed_paths.insert(rel.clone());
            apply_direct_import_event(
                &mut self.debouncer,
                &mut self.held_retries,
                &mut self.in_flight,
                &mut direct_targets,
                &rel,
                state,
                &self.importable_exts,
            );
        }

        for target in direct_targets {
            self.debouncer.note(target, now);
        }
        let pending_targets = self.debouncer.pending_paths();
        self.deferred_dependency_events
            .note_later_targets(&pending_targets);

        if self.in_flight.is_some()
            || self.dependency_index_retry_in_flight
            || self.debouncer.has_pending()
        {
            self.deferred_dependency_events
                .defer_paths(observed_paths, &pending_targets);
            return;
        }

        for rel in observed_paths {
            if let Some(owners) = self.dependency_index.get(&rel) {
                for owner in owners {
                    note_importable_target(&mut self.debouncer, owner, now, &self.importable_exts);
                }
            }
        }
    }

    fn spawn_batch(
        &mut self,
        window: &MainWindow,
        session: &Rc<RefCell<EditorSession>>,
        floating_windows: &FloatingWindows,
        thumbnails: &ThumbnailCache,
        batch: Vec<String>,
    ) {
        let job_id = {
            let mut session = session.borrow_mut();
            session.enqueue_job(EditorJobKind::ImportAssets, auto_import_label(&batch))
        };
        let cancel = ImportBatchCancellation::new();
        self.in_flight = Some(ImportFlight::new(job_id, cancel.clone(), batch.clone()));
        sync_hints(
            window,
            session,
            floating_windows,
            thumbnails,
            &[EditorRefreshHint::Jobs],
        );
        let worker = spawn_import_worker(
            self.tx.clone(),
            job_id,
            self.import_service.clone(),
            cancel,
            batch,
        );
        self.worker_threads.push(worker);
    }

    pub(super) fn request_cancel(&mut self, job_id: EditorJobId) -> bool {
        self.in_flight
            .as_ref()
            .is_some_and(|flight| flight.request_cancel(job_id))
    }

    fn owns_flight(&self, job_id: EditorJobId) -> bool {
        self.in_flight
            .as_ref()
            .is_some_and(|flight| flight.matches(job_id))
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
        window: &MainWindow,
        session: &Rc<RefCell<EditorSession>>,
        floating_windows: &FloatingWindows,
        thumbnails: &ThumbnailCache,
        job_id: EditorJobId,
        failure: BackgroundWorkerFailure,
    ) -> bool {
        let Some(flight) = self.finish_flight(job_id) else {
            return false;
        };
        let effect = apply_background_import_failure(&mut session.borrow_mut(), flight, failure);
        if let Some(batch) = effect.retry_batch {
            self.held_retries
                .hold_with_unavailable(batch.paths, batch.unavailable);
        }
        sync_hints(
            window,
            session,
            floating_windows,
            thumbnails,
            &effect.refresh_hints,
        );
        true
    }

    fn drain_worker_messages(
        &mut self,
        window: &MainWindow,
        session: &Rc<RefCell<EditorSession>>,
        floating_windows: &FloatingWindows,
        thumbnails: &ThumbnailCache,
        now: Instant,
    ) -> ImportedAssetChanges {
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
                        let mut session = session.borrow_mut();
                        session.start_job(job_id);
                    }
                    jobs_dirty = true;
                    push_console_entry_synced(
                        window,
                        session,
                        floating_windows,
                        ConsoleEntry::info(
                            format!("Auto-importing {count} asset(s) in the background."),
                            "assets",
                        ),
                    );
                }
                ImportWorkerMessage::Progress { job_id, progress } => {
                    if let ImportBatchProgress::PlanExpanded { source_paths } = &progress {
                        if let Some(flight) = self
                            .in_flight
                            .as_mut()
                            .filter(|flight| flight.matches(job_id))
                        {
                            flight.retain_expanded_sources(source_paths);
                        }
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
                    pending_progress =
                        Some(import_progress_update(job_id, progress, current_percent));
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
                                        note_importable_target(
                                            &mut self.debouncer,
                                            &target,
                                            now,
                                            &self.importable_exts,
                                        );
                                    }
                                }
                                Err(error) => {
                                    push_console_entry_synced(
                                        window,
                                        session,
                                        floating_windows,
                                        ConsoleEntry::warn(
                                            format!(
                                                "Auto-import dependency tracking refresh failed: {error}"
                                            ),
                                            "assets",
                                        ),
                                    );
                                    self.spawn_dependency_index_retry();
                                }
                            }
                            let apply = {
                                let mut session = session.borrow_mut();
                                let apply =
                                    session.apply_background_import(&outcomes, &generation_sha256);
                                if apply.is_success() {
                                    session.clear_import_diagnostics_for_sources(&flight.batch);
                                }
                                apply
                            };
                            let effect = apply_background_import_terminal(
                                &mut session.borrow_mut(),
                                flight,
                                BackgroundImportResult::Published {
                                    outcomes: &outcomes,
                                    apply,
                                },
                            );
                            changes.extend(effect.changes);
                            if let Some(batch) = effect.retry_batch {
                                self.held_retries
                                    .hold_with_unavailable(batch.paths, batch.unavailable);
                            }
                            sync_hints(
                                window,
                                session,
                                floating_windows,
                                thumbnails,
                                &effect.refresh_hints,
                            );
                            jobs_dirty = true;
                            jobs_synced = true;
                        }
                        (ImportBatchCompletion::Cancelled, None) => {
                            let effect = apply_background_import_terminal(
                                &mut session.borrow_mut(),
                                flight,
                                BackgroundImportResult::Cancelled,
                            );
                            if let Some(batch) = effect.retry_batch {
                                self.held_retries
                                    .hold_with_unavailable(batch.paths, batch.unavailable);
                            }
                            jobs_dirty = true;
                            sync_hints(
                                window,
                                session,
                                floating_windows,
                                thumbnails,
                                &effect.refresh_hints,
                            );
                            jobs_synced = true;
                        }
                        _ => unreachable!(
                            "atomic import completion and dependency refresh must agree"
                        ),
                    }
                }
                ImportWorkerMessage::ImportFailed { job_id, failure } => {
                    jobs_dirty |= flush_pending_progress(session, &mut pending_progress);
                    let completed = self.finish_failed_import(
                        window,
                        session,
                        floating_windows,
                        thumbnails,
                        job_id,
                        BackgroundWorkerFailure::Import(failure),
                    );
                    jobs_dirty |= completed;
                    jobs_synced |= completed;
                }
                ImportWorkerMessage::WorkerFailed { job_id, error } => {
                    jobs_dirty |= flush_pending_progress(session, &mut pending_progress);
                    let completed = self.finish_failed_import(
                        window,
                        session,
                        floating_windows,
                        thumbnails,
                        job_id,
                        BackgroundWorkerFailure::Infrastructure(error),
                    );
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
                                note_importable_target(
                                    &mut self.debouncer,
                                    &target,
                                    now,
                                    &self.importable_exts,
                                );
                            }
                        }
                        Err(error) => {
                            push_console_entry_synced(
                                window,
                                session,
                                floating_windows,
                                ConsoleEntry::warn(
                                    format!(
                                        "Auto-import dependency tracking retry failed: {error}"
                                    ),
                                    "assets",
                                ),
                            );
                            sync_hints(
                                window,
                                session,
                                floating_windows,
                                thumbnails,
                                &[EditorRefreshHint::Console],
                            );
                        }
                    }
                }
            }
        }
        jobs_dirty |= flush_pending_progress(session, &mut pending_progress);
        if jobs_dirty && !jobs_synced {
            sync_hints(
                window,
                session,
                floating_windows,
                thumbnails,
                &[EditorRefreshHint::Jobs],
            );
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

    pub(super) fn shutdown(&mut self) {
        cancel_and_join_threads(&mut self.in_flight, &mut self.worker_threads);
        self.dependency_index_retry_in_flight = false;
    }
}

impl Drop for ImportWatcher {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn sync_hints(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    thumbnails: &ThumbnailCache,
    hints: &[EditorRefreshHint],
) {
    let snapshot = session.borrow().snapshot();
    sync_hints_surfaces(window, &snapshot, hints, floating_windows, thumbnails);
}

#[cfg(test)]
#[path = "../../tests/app/background_work/import_watcher/atomic_batch_tests/mod.rs"]
mod atomic_batch_tests;
#[cfg(test)]
#[path = "../../tests/app/background_work/import_watcher/package_reload_tests/mod.rs"]
mod package_reload_tests;
#[cfg(test)]
#[path = "../../tests/app/background_work/import_watcher/queue_tests/mod.rs"]
mod queue_tests;
#[cfg(test)]
#[path = "../../tests/app/background_work/import_watcher/test_support/mod.rs"]
mod test_support;
#[cfg(test)]
#[path = "../../tests/app/background_work/import_watcher/mod.rs"]
mod tests;

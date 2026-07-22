//! Background auto-import watcher for project assets.
//!
//! Watches `<project>/assets` (via [`acacia_import::AssetWatcher`]) and, when an
//! importable file settles, reimports it off the UI thread and folds the result
//! back into editor state without disturbing the undo history (Workstream C,
//! C1 + C2).
//!
//! Shape:
//! - **Debounce.** Filesystem events are noisy — a Blender export writes several
//!   files in a rapid burst, and editors write-then-atomic-rename. Each event
//!   (re)stamps its path in a per-path map; a path is only imported once it has
//!   been *quiescent* for [`DEBOUNCE_WINDOW`], so one burst collapses into one
//!   registry load/save cycle (see [`ImportDebouncer`]).
//! - **Single in-flight worker.** At most one import worker runs at a time
//!   ([`ImportWatcher::in_flight`]). New quiescent batches stay in the debounce
//!   map and are picked up once the slot frees — they queue, they never spawn a
//!   second concurrent worker.
//! - **Import lock.** The worker holds [`EditorSession::import_lock`] around each
//!   file's registry read-modify-write, the same lock the UI-thread manual
//!   imports take, so the two paths serialize (closing a latent last-writer-wins
//!   race on `assets.registry`).
//! - **Filtering.** Registered source files and importer-declared inputs route
//!   to the source assets that own them;
//!   hidden files, editor temp/atomic-rename scratch, the registry file, and the
//!   `.acacia-cache` import cache are ignored. The cache lives at
//!   `<project>/.acacia-cache`, a sibling of `assets`, so it is outside the watch
//!   root by construction.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use std::cell::RefCell;

use acacia_editor::project;
use acacia_editor::session::EditorSession;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorJobId, EditorJobKind, EditorJobStatus, EditorRefreshHint,
};
use acacia_editor::state::ConsoleEntry;
use acacia_import::{AssetWatcher, WatchEvent};

use crate::thumbnails::ThumbnailCache;
use crate::MainWindow;

use super::super::console::push_console_entry_synced;
use super::super::floating_windows::FloatingWindows;
use super::super::surface_sync::sync_hints_surfaces;

/// Per-path quiescence window: a path must see no new event for this long before
/// it is imported. Middle of the plan's 300-500ms range: long enough to collapse
/// a multi-file export burst into one cycle, short enough to feel immediate.
const DEBOUNCE_WINDOW: Duration = Duration::from_millis(400);

pub(super) mod events;
use events::*;
mod workers;
#[cfg(test)]
use workers::visit_until_cancelled;
use workers::{spawn_dependency_index_refresh, spawn_import_worker};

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
    import_lock: Arc<Mutex<()>>,
    tx: std::sync::mpsc::Sender<ImportWorkerMessage>,
    rx: std::sync::mpsc::Receiver<ImportWorkerMessage>,
    in_flight: Option<ImportFlight>,
    dependency_index_retry_in_flight: bool,
    worker_threads: Vec<JoinHandle<()>>,
}

struct ImportFlight {
    job_id: EditorJobId,
    cancel: Arc<AtomicBool>,
}

impl ImportFlight {
    fn matches(&self, job_id: EditorJobId) -> bool {
        self.job_id == job_id
    }

    fn request_cancel(&self, job_id: EditorJobId) -> bool {
        if !self.matches(job_id) {
            return false;
        }
        self.cancel.store(true, Ordering::SeqCst);
        true
    }

    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

impl ImportWatcher {
    fn new(
        project_dir: PathBuf,
        package_manifest_bytes: Vec<u8>,
        importable_exts: Vec<String>,
        dependency_index: ImportDependencyIndex,
        import_lock: Arc<Mutex<()>>,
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
            import_lock,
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
            self.spawn_batch(window, session, floating_windows, thumbnails, batch);
        }
        changes
    }

    fn refresh_package_importers(&mut self) {
        if self.dependency_index_retry_in_flight {
            return;
        }
        let changed = match importable_extensions_if_packages_changed(
            &self.project_dir,
            &self.package_manifest_bytes,
        ) {
            Ok(changed) => changed,
            Err(_) => return,
        };
        let Some((manifest_bytes, importable_exts)) = changed else {
            return;
        };
        self.package_manifest_bytes = manifest_bytes;
        self.importable_exts = importable_exts;
        match project::project_import_dependency_index(&self.project_dir) {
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
            direct_targets.extend(direct_event_targets(&rel, state, &self.importable_exts));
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
                    self.debouncer.note(owner.clone(), now);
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
        let cancel = Arc::new(AtomicBool::new(false));
        self.in_flight = Some(ImportFlight {
            job_id,
            cancel: Arc::clone(&cancel),
        });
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
            self.project_dir.clone(),
            Arc::clone(&self.import_lock),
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

    fn finish_flight(&mut self, job_id: EditorJobId) -> bool {
        if !self.owns_flight(job_id) {
            return false;
        }
        self.in_flight = None;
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
                    push_console_entry_synced(
                        window,
                        session,
                        floating_windows,
                        ConsoleEntry::info(
                            format!("Auto-importing {count} asset(s) in the background."),
                            "assets",
                        ),
                    );
                    sync_hints(
                        window,
                        session,
                        floating_windows,
                        thumbnails,
                        &[EditorRefreshHint::Jobs],
                    );
                }
                ImportWorkerMessage::Completed {
                    job_id,
                    outcomes,
                    failures,
                    dependency_index,
                    cancelled,
                } => {
                    let cancelled = cancelled
                        || self.flight_cancelled(job_id)
                        || job_status(session, job_id) == Some(EditorJobStatus::Cancelled);
                    if !self.finish_flight(job_id) {
                        continue;
                    }
                    match apply_dependency_index_refresh(
                        &mut self.dependency_index,
                        &mut self.deferred_dependency_events,
                        dependency_index,
                    ) {
                        Ok(targets) => {
                            for target in targets {
                                self.debouncer.note(target, now);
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
                    // Reload the registry the worker already wrote, preserving
                    // undo history, and log the per-asset / batch line.
                    {
                        let mut session = session.borrow_mut();
                        session.apply_background_import(&outcomes);
                    }
                    changes.extend(import_outcome_changes(&outcomes));
                    for failure in &failures {
                        push_console_entry_synced(
                            window,
                            session,
                            floating_windows,
                            ConsoleEntry::warn(
                                format!(
                                    "Auto-import failed for {}: {}",
                                    failure.path, failure.error
                                ),
                                "assets",
                            ),
                        );
                    }
                    if !cancelled {
                        let mut session = session.borrow_mut();
                        if failures.is_empty() {
                            session.complete_job(job_id, completed_message(&outcomes));
                        } else if outcomes.is_empty() {
                            session.fail_job(
                                job_id,
                                EditorCommandErrorKind::Asset,
                                "Auto-import failed.",
                            );
                        } else {
                            session.complete_job(
                                job_id,
                                format!(
                                    "Auto-imported {}, {} failed.",
                                    outcomes.len(),
                                    failures.len()
                                ),
                            );
                        }
                    }
                    sync_hints(
                        window,
                        session,
                        floating_windows,
                        thumbnails,
                        &[
                            EditorRefreshHint::Assets,
                            EditorRefreshHint::Jobs,
                            EditorRefreshHint::Console,
                        ],
                    );
                }
                ImportWorkerMessage::Failed { job_id, error } => {
                    let cancelled = self.flight_cancelled(job_id)
                        || job_status(session, job_id) == Some(EditorJobStatus::Cancelled);
                    if !self.finish_flight(job_id) {
                        continue;
                    }
                    push_console_entry_synced(
                        window,
                        session,
                        floating_windows,
                        ConsoleEntry::warn(format!("Auto-import worker failed: {error}"), "assets"),
                    );
                    if !cancelled {
                        let mut session = session.borrow_mut();
                        session.fail_job(
                            job_id,
                            EditorCommandErrorKind::Unknown,
                            "Auto-import failed.",
                        );
                    }
                    sync_hints(
                        window,
                        session,
                        floating_windows,
                        thumbnails,
                        &[EditorRefreshHint::Jobs],
                    );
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
                                self.debouncer.note(target, now);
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
        changes
    }

    fn spawn_dependency_index_retry(&mut self) {
        if self.dependency_index_retry_in_flight {
            return;
        }
        self.dependency_index_retry_in_flight = true;
        let worker = spawn_dependency_index_refresh(self.tx.clone(), self.project_dir.clone());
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

fn reap_finished_threads(worker_threads: &mut Vec<JoinHandle<()>>) -> usize {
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

fn cancel_and_join_threads(
    in_flight: &mut Option<ImportFlight>,
    worker_threads: &mut Vec<JoinHandle<()>>,
) {
    if let Some(flight) = in_flight.as_ref() {
        flight.request_cancel(flight.job_id);
    }
    for worker in worker_threads.drain(..) {
        let _ = worker.join();
    }
    *in_flight = None;
}

fn job_status(
    session: &Rc<RefCell<EditorSession>>,
    job_id: EditorJobId,
) -> Option<EditorJobStatus> {
    session
        .borrow()
        .jobs()
        .iter()
        .find(|job| job.id == job_id)
        .map(|job| job.status.clone())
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

/// Build the auto-import watcher for the open project, or `None` (logged) if the
/// importer set cannot be resolved or the OS watch cannot be established — the
/// editor runs fine without auto-import.
pub(super) fn build_import_watcher(
    session: &Rc<RefCell<EditorSession>>,
    project_dir: &Path,
) -> Option<ImportWatcher> {
    let package_manifest_bytes = match std::fs::read(project_dir.join("acacia.toml")) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("acacia-editor-shell: auto-import watcher disabled: {error}");
            return None;
        }
    };
    let importable_exts = match project::project_importable_extensions(project_dir) {
        Ok(extensions) => extensions,
        Err(error) => {
            eprintln!("acacia-editor-shell: auto-import watcher disabled: {error}");
            return None;
        }
    };
    let import_lock = session.borrow().import_lock();
    let dependency_index = match project::project_import_dependency_index(project_dir) {
        Ok(index) => index,
        Err(error) => {
            eprintln!("acacia-editor-shell: auto-import watcher disabled: {error}");
            return None;
        }
    };
    match ImportWatcher::new(
        project_dir.to_path_buf(),
        package_manifest_bytes,
        importable_exts,
        dependency_index,
        import_lock,
    ) {
        Ok(watcher) => Some(watcher),
        Err(error) => {
            eprintln!("acacia-editor-shell: auto-import watcher disabled: {error}");
            None
        }
    }
}

#[cfg(test)]
mod tests;

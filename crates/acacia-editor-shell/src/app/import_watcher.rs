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
//! - **Import lock.** The worker holds [`EditorService::import_lock`] around each
//!   file's registry read-modify-write, the same lock the UI-thread manual
//!   imports take, so the two paths serialize (closing a latent last-writer-wins
//!   race on `assets.registry`).
//! - **Filtering.** Registered source files, importer-declared external inputs,
//!   and model settings sidecars route to the source assets that own them;
//!   hidden files, editor temp/atomic-rename scratch, the registry file, and the
//!   `.acacia-cache` import cache are ignored. The cache lives at
//!   `<project>/.acacia-cache`, a sibling of `assets`, so it is outside the watch
//!   root by construction.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use std::cell::RefCell;

use acacia_core::AssetId;
use acacia_editor::host::EditorHost;
use acacia_editor::project::{self, ProjectImportOptions, ProjectImportOutcome};
use acacia_editor::service::{
    EditorCommandErrorKind, EditorJobId, EditorJobKind, EditorRefreshHint,
};
use acacia_editor::state::AssetEntry;
use acacia_editor::state::ConsoleEntry;
use acacia_import::{AssetWatcher, WatchEvent};

use crate::MainWindow;

use super::console::push_console_entry_synced;
use super::surface_sync::sync_hints_surfaces;

/// Per-path quiescence window: a path must see no new event for this long before
/// it is imported. Middle of the plan's 300-500ms range: long enough to collapse
/// a multi-file export burst into one cycle, short enough to feel immediate.
const DEBOUNCE_WINDOW: Duration = Duration::from_millis(400);

/// Model settings sidecars and the model source extensions they belong to. A
/// sidecar edit reimports its model file (dirty-tracking already hashes the
/// sidecar as an input, so a plain reimport of the model picks up the change).
/// `.glb` and `.gltf` share the `.gltfimport` sidecar, so it maps to both.
const MODEL_SIDECARS: &[(&str, &[&str])] = &[
    ("fbximport", &["fbx"]),
    ("gltfimport", &["gltf", "glb"]),
    ("objimport", &["obj"]),
];

mod events;
pub(super) use events::*;

/// Owns the OS watch, the debounce map, the single in-flight slot, and the
/// worker channel. Moved into the viewport timer closure, which drives it once
/// per tick via [`ImportWatcher::tick`].
pub(super) struct ImportWatcher {
    watcher: AssetWatcher,
    /// The project directory (== `EditorService::project_path`), used to resolve
    /// relative paths for the worker and to probe sidecar model siblings.
    project_dir: PathBuf,
    /// The canonical `<project>/assets` directory, used to strip event prefixes.
    watch_root: PathBuf,
    importable_exts: HashSet<String>,
    dependency_index: ImportDependencyIndex,
    deferred_dependency_events: DeferredDependencyEvents,
    debouncer: ImportDebouncer,
    import_lock: Arc<Mutex<()>>,
    tx: std::sync::mpsc::Sender<ImportWorkerMessage>,
    rx: std::sync::mpsc::Receiver<ImportWorkerMessage>,
    in_flight: Option<EditorJobId>,
    dependency_index_retry_in_flight: bool,
}

impl ImportWatcher {
    fn new(
        project_dir: PathBuf,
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
            importable_exts: importable_exts.into_iter().collect(),
            dependency_index,
            deferred_dependency_events: DeferredDependencyEvents::default(),
            debouncer: ImportDebouncer::new(DEBOUNCE_WINDOW),
            import_lock,
            tx,
            rx,
            in_flight: None,
            dependency_index_retry_in_flight: false,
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
        host: &Rc<RefCell<EditorHost>>,
    ) -> ImportedAssetChanges {
        let now = Instant::now();
        let changes = self.drain_worker_messages(window, host, now);
        self.drain_fs_events(now);
        if let Some(batch) = self.debouncer.next_batch(
            now,
            self.in_flight.is_some() || self.dependency_index_retry_in_flight,
        ) {
            self.spawn_batch(window, host, batch);
        }
        changes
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
            direct_targets.extend(direct_event_targets(
                &rel,
                state,
                &self.importable_exts,
                |candidate| self.project_dir.join(candidate).is_file(),
            ));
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
        host: &Rc<RefCell<EditorHost>>,
        batch: Vec<String>,
    ) {
        let job_id = {
            let mut host = host.borrow_mut();
            host.service_mut()
                .enqueue_job(EditorJobKind::ImportAssets, auto_import_label(&batch))
        };
        self.in_flight = Some(job_id);
        sync_hints(window, host, &[EditorRefreshHint::Jobs]);
        spawn_import_worker(
            self.tx.clone(),
            job_id,
            self.project_dir.clone(),
            Arc::clone(&self.import_lock),
            batch,
        );
    }

    fn drain_worker_messages(
        &mut self,
        window: &MainWindow,
        host: &Rc<RefCell<EditorHost>>,
        now: Instant,
    ) -> ImportedAssetChanges {
        let mut changes = ImportedAssetChanges::default();
        while let Ok(message) = self.rx.try_recv() {
            match message {
                ImportWorkerMessage::Started { job_id, count } => {
                    {
                        let mut host = host.borrow_mut();
                        host.service_mut().start_job(job_id);
                    }
                    push_console_entry_synced(
                        window,
                        host,
                        ConsoleEntry::info(
                            format!("Auto-importing {count} asset(s) in the background."),
                            "assets",
                        ),
                    );
                    sync_hints(window, host, &[EditorRefreshHint::Jobs]);
                }
                ImportWorkerMessage::Completed {
                    job_id,
                    outcomes,
                    failures,
                    dependency_index,
                } => {
                    self.in_flight = None;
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
                                host,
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
                    let before = host.borrow().service().snapshot().assets;
                    {
                        let mut host = host.borrow_mut();
                        host.service_mut().apply_background_import(&outcomes);
                    }
                    let after = host.borrow().service().snapshot().assets;
                    changes.extend(imported_asset_changes(&before, &after));
                    for failure in &failures {
                        push_console_entry_synced(
                            window,
                            host,
                            ConsoleEntry::warn(
                                format!(
                                    "Auto-import failed for {}: {}",
                                    failure.path, failure.error
                                ),
                                "assets",
                            ),
                        );
                    }
                    {
                        let mut host = host.borrow_mut();
                        let service = host.service_mut();
                        if failures.is_empty() {
                            service.complete_job(job_id, completed_message(&outcomes));
                        } else if outcomes.is_empty() {
                            service.fail_job(
                                job_id,
                                EditorCommandErrorKind::Asset,
                                "Auto-import failed.",
                            );
                        } else {
                            service.complete_job(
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
                        host,
                        &[
                            EditorRefreshHint::Assets,
                            EditorRefreshHint::Jobs,
                            EditorRefreshHint::Console,
                        ],
                    );
                }
                ImportWorkerMessage::Failed { job_id, error } => {
                    self.in_flight = None;
                    push_console_entry_synced(
                        window,
                        host,
                        ConsoleEntry::warn(format!("Auto-import worker failed: {error}"), "assets"),
                    );
                    {
                        let mut host = host.borrow_mut();
                        host.service_mut().fail_job(
                            job_id,
                            EditorCommandErrorKind::Unknown,
                            "Auto-import failed.",
                        );
                    }
                    sync_hints(window, host, &[EditorRefreshHint::Jobs]);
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
                                host,
                                ConsoleEntry::warn(
                                    format!(
                                        "Auto-import dependency tracking retry failed: {error}"
                                    ),
                                    "assets",
                                ),
                            );
                            sync_hints(window, host, &[EditorRefreshHint::Console]);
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
        spawn_dependency_index_refresh(self.tx.clone(), self.project_dir.clone());
    }
}

fn sync_hints(window: &MainWindow, host: &Rc<RefCell<EditorHost>>, hints: &[EditorRefreshHint]) {
    let snapshot = host.borrow().service().snapshot();
    sync_hints_surfaces(window, &snapshot, hints);
}

/// Run a debounced batch import on a detached thread. Each file's registry
/// read-modify-write is bracketed by the shared import lock (dropped between
/// files so a UI-thread manual import can interleave, and so a large model's
/// import does not hold the lock across the whole batch). The blocking work is
/// wrapped in `catch_unwind` so a panicking importer resolves the job as
/// `Failed` rather than leaving it stuck `Running`. Sends are best-effort: a
/// gone receiver means the editor is shutting down.
fn spawn_import_worker(
    tx: std::sync::mpsc::Sender<ImportWorkerMessage>,
    job_id: EditorJobId,
    project_dir: PathBuf,
    import_lock: Arc<Mutex<()>>,
    batch: Vec<String>,
) {
    std::thread::spawn(move || {
        let _ = tx.send(ImportWorkerMessage::Started {
            job_id,
            count: batch.len(),
        });
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut outcomes = Vec::new();
            let mut failures = Vec::new();
            for rel in &batch {
                let source_file = project_dir.join(rel);
                // The file may have been deleted between the event and now
                // (create-then-delete scratch that slipped the filter): skip it
                // silently rather than reporting a spurious failure.
                if !source_file.is_file() {
                    continue;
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
            }
            let dependency_index = project::project_import_dependency_index(&project_dir)
                .map_err(|error| error.to_string());
            (outcomes, failures, dependency_index)
        }));
        let message = match result {
            Ok((outcomes, failures, dependency_index)) => ImportWorkerMessage::Completed {
                job_id,
                outcomes,
                failures,
                dependency_index,
            },
            Err(_) => ImportWorkerMessage::Failed {
                job_id,
                error: "the auto-import worker thread panicked".to_string(),
            },
        };
        let _ = tx.send(message);
    });
}

fn spawn_dependency_index_refresh(
    tx: std::sync::mpsc::Sender<ImportWorkerMessage>,
    project_dir: PathBuf,
) {
    std::thread::spawn(move || {
        let dependency_index = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            project::project_import_dependency_index(&project_dir)
                .map_err(|error| error.to_string())
        }))
        .unwrap_or_else(|_| Err("dependency tracking refresh panicked".to_string()));
        let _ = tx.send(ImportWorkerMessage::DependencyIndexRefreshed { dependency_index });
    });
}

/// Build the auto-import watcher for the open project, or `None` (logged) if the
/// importer set cannot be resolved or the OS watch cannot be established — the
/// editor runs fine without auto-import.
pub(super) fn build_import_watcher(
    host: &Rc<RefCell<EditorHost>>,
    project_dir: &Path,
) -> Option<ImportWatcher> {
    let importable_exts = match project::project_importable_extensions(project_dir) {
        Ok(extensions) => extensions,
        Err(error) => {
            eprintln!("acacia-editor-shell: auto-import watcher disabled: {error}");
            return None;
        }
    };
    let import_lock = host.borrow().service().import_lock();
    let dependency_index = match project::project_import_dependency_index(project_dir) {
        Ok(index) => index,
        Err(error) => {
            eprintln!("acacia-editor-shell: auto-import watcher disabled: {error}");
            return None;
        }
    };
    match ImportWatcher::new(
        project_dir.to_path_buf(),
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

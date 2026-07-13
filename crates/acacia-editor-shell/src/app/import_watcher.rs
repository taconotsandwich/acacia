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

type ImportDependencyIndex = HashMap<String, Vec<String>>;

/// A terminal outcome of the background worker, sent back to the UI thread and
/// drained by the viewport tick.
pub(super) enum ImportWorkerMessage {
    /// The worker began the batch. Flips the (queued) job to running.
    Started { job_id: EditorJobId, count: usize },
    /// The worker finished the batch: `outcomes` imported, `failures` did not.
    Completed {
        job_id: EditorJobId,
        outcomes: Vec<ProjectImportOutcome>,
        failures: Vec<ImportFailure>,
        dependency_index: Result<ImportDependencyIndex, String>,
    },
    DependencyIndexRefreshed {
        dependency_index: Result<ImportDependencyIndex, String>,
    },
    /// The worker itself failed catastrophically (e.g. it panicked). Distinct
    /// from a per-file failure, which travels in `Completed.failures`.
    Failed { job_id: EditorJobId, error: String },
}

/// A single file that failed to import, with the source path for the console.
pub(super) struct ImportFailure {
    pub(super) path: String,
    pub(super) error: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ImportedAssetChanges {
    pub(super) changed: Vec<AssetId>,
    pub(super) removed: Vec<AssetId>,
}

impl ImportedAssetChanges {
    pub(super) fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.removed.is_empty()
    }

    pub(super) fn extend(&mut self, other: Self) {
        self.changed.extend(other.changed);
        self.removed.extend(other.removed);
        self.changed.sort_by_key(ToString::to_string);
        self.changed.dedup();
        self.removed.sort_by_key(ToString::to_string);
        self.removed.dedup();
    }
}

pub(super) struct ImportedAssetFingerprintTracker {
    fingerprints: HashMap<AssetId, String>,
}

impl ImportedAssetFingerprintTracker {
    pub(super) fn new(assets: &[AssetEntry]) -> Self {
        Self {
            fingerprints: asset_fingerprints(assets),
        }
    }

    pub(super) fn update(&mut self, assets: &[AssetEntry]) -> ImportedAssetChanges {
        let next = asset_fingerprints(assets);
        let mut changes = ImportedAssetChanges {
            changed: next
                .iter()
                .filter_map(|(id, fingerprint)| {
                    (self.fingerprints.get(id) != Some(fingerprint)).then_some(*id)
                })
                .collect(),
            removed: self
                .fingerprints
                .keys()
                .filter(|id| !next.contains_key(id))
                .copied()
                .collect(),
        };
        changes.changed.sort_by_key(ToString::to_string);
        changes.removed.sort_by_key(ToString::to_string);
        self.fingerprints = next;
        changes
    }
}

fn asset_fingerprints(assets: &[AssetEntry]) -> HashMap<AssetId, String> {
    assets
        .iter()
        .filter_map(|asset| {
            asset
                .id
                .parse::<AssetId>()
                .ok()
                .map(|id| (id, asset.import_fingerprint.clone()))
        })
        .collect()
}

fn imported_asset_changes(before: &[AssetEntry], after: &[AssetEntry]) -> ImportedAssetChanges {
    let before: HashMap<AssetId, &str> = before
        .iter()
        .filter_map(|asset| {
            asset
                .id
                .parse::<AssetId>()
                .ok()
                .map(|id| (id, asset.import_fingerprint.as_str()))
        })
        .collect();
    let after: HashMap<AssetId, &str> = after
        .iter()
        .filter_map(|asset| {
            asset
                .id
                .parse::<AssetId>()
                .ok()
                .map(|id| (id, asset.import_fingerprint.as_str()))
        })
        .collect();
    let mut changes = ImportedAssetChanges {
        changed: after
            .iter()
            .filter_map(|(id, fingerprint)| {
                (before.get(id).copied() != Some(*fingerprint)).then_some(*id)
            })
            .collect(),
        removed: before
            .keys()
            .filter(|id| !after.contains_key(id))
            .copied()
            .collect(),
    };
    changes.changed.sort_by_key(ToString::to_string);
    changes.removed.sort_by_key(ToString::to_string);
    changes
}

/// How a filesystem event routes: ignore it, import this path, or reimport the
/// model source(s) a settings sidecar belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum EventClass {
    Ignore,
    Import(String),
    Sidecar(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EventState {
    Present,
    Removed,
}

/// Per-path debounce map. Keys are project-relative paths (`assets/hero.fbx`).
struct ImportDebouncer {
    window: Duration,
    pending: HashMap<String, Instant>,
}

impl ImportDebouncer {
    fn new(window: Duration) -> Self {
        Self {
            window,
            pending: HashMap::new(),
        }
    }

    /// Record (or reset) an event for `path` seen at `at`.
    fn note(&mut self, path: String, at: Instant) {
        self.pending.insert(path, at);
    }

    /// Remove and return the paths that have been quiescent (no event within the
    /// window) as of `now`, in deterministic (sorted) order.
    fn take_quiescent(&mut self, now: Instant) -> Vec<String> {
        let mut ready: Vec<String> = self
            .pending
            .iter()
            .filter(|(_, seen)| now.saturating_duration_since(**seen) >= self.window)
            .map(|(path, _)| path.clone())
            .collect();
        for path in &ready {
            self.pending.remove(path);
        }
        ready.sort();
        ready
    }

    /// The next batch to hand a worker: a quiescent batch, but only when no
    /// worker is already `in_flight`. While one is in flight the quiescent paths
    /// stay in the map and are returned on a later call — they queue, they do
    /// not spawn a second worker.
    fn next_batch(&mut self, now: Instant, in_flight: bool) -> Option<Vec<String>> {
        if in_flight {
            return None;
        }
        let batch = self.take_quiescent(now);
        (!batch.is_empty()).then_some(batch)
    }

    fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    fn pending_paths(&self) -> BTreeSet<String> {
        self.pending.keys().cloned().collect()
    }
}

#[derive(Default)]
struct DeferredDependencyEvents {
    handled_after_event: BTreeMap<String, BTreeSet<String>>,
}

impl DeferredDependencyEvents {
    fn defer_paths(
        &mut self,
        paths: impl IntoIterator<Item = String>,
        handled_after_event: &BTreeSet<String>,
    ) {
        for path in paths {
            self.handled_after_event
                .entry(path)
                .or_default()
                .extend(handled_after_event.iter().cloned());
        }
    }

    fn note_later_targets(&mut self, targets: &BTreeSet<String>) {
        for handled in self.handled_after_event.values_mut() {
            handled.extend(targets.iter().cloned());
        }
    }

    fn resolve_after_refresh(&mut self, index: &ImportDependencyIndex) -> Vec<String> {
        let mut targets = BTreeSet::new();
        for (path, handled) in std::mem::take(&mut self.handled_after_event) {
            if let Some(owners) = index.get(&path) {
                targets.extend(
                    owners
                        .iter()
                        .filter(|owner| !handled.contains(*owner))
                        .cloned(),
                );
            }
        }
        targets.into_iter().collect()
    }
}

fn apply_dependency_index_refresh(
    current: &mut ImportDependencyIndex,
    deferred: &mut DeferredDependencyEvents,
    refreshed: Result<ImportDependencyIndex, String>,
) -> Result<Vec<String>, String> {
    let refreshed = refreshed?;
    *current = refreshed;
    Ok(deferred.resolve_after_refresh(current))
}

/// The lowercased final extension of a path's file name, or `None` for a dotfile
/// / no-extension name.
fn extension_of(rel_path: &str) -> Option<String> {
    let name = rel_path.rsplit('/').next().unwrap_or(rel_path);
    let (stem, ext) = name.rsplit_once('.')?;
    if stem.is_empty() {
        return None;
    }
    Some(ext.to_lowercase())
}

/// Replace a path's final extension (`hero.gltfimport` + `glb` -> `hero.glb`).
fn replace_extension(rel_path: &str, new_ext: &str) -> String {
    match rel_path.rsplit_once('.') {
        Some((stem, _)) => format!("{stem}.{new_ext}"),
        None => format!("{rel_path}.{new_ext}"),
    }
}

/// Registry/output artifacts, hidden files, and editor temp / atomic-rename
/// scratch files that must never trigger an import.
fn is_ignored_path(rel_path: &str) -> bool {
    let name = rel_path.rsplit('/').next().unwrap_or(rel_path);
    // Hidden files and any hidden directory in the path (covers `.acacia-cache`
    // defensively, though it is outside the watch root).
    if rel_path
        .split('/')
        .any(|component| component.starts_with('.'))
    {
        return true;
    }
    // Editor scratch: `hero.fbx~`, vim swap files.
    if name.ends_with('~') {
        return true;
    }
    // The registry file itself (defensive: it lives outside the watch root).
    if name.eq_ignore_ascii_case("assets.registry") {
        return true;
    }
    matches!(
        extension_of(rel_path).as_deref(),
        Some("tmp") | Some("registry") | Some("swp") | Some("swx") | Some("bak")
    )
}

/// Classify a filesystem event on a project-relative path.
fn classify_event(rel_path: &str, importable_exts: &HashSet<String>) -> EventClass {
    if is_ignored_path(rel_path) {
        return EventClass::Ignore;
    }
    let Some(ext) = extension_of(rel_path) else {
        return EventClass::Ignore;
    };
    if let Some((_, model_exts)) = MODEL_SIDECARS.iter().find(|(sidecar, _)| *sidecar == ext) {
        let candidates = model_exts
            .iter()
            .filter(|model_ext| importable_exts.contains(**model_ext))
            .map(|model_ext| replace_extension(rel_path, model_ext))
            .collect();
        return EventClass::Sidecar(candidates);
    }
    if importable_exts.contains(&ext) {
        return EventClass::Import(rel_path.to_string());
    }
    EventClass::Ignore
}

#[cfg(test)]
fn event_import_targets(
    rel_path: &str,
    state: EventState,
    importable_exts: &HashSet<String>,
    dependency_index: &ImportDependencyIndex,
    source_exists: impl FnMut(&str) -> bool,
) -> Vec<String> {
    if is_ignored_path(rel_path) {
        return Vec::new();
    }

    let mut targets = direct_event_targets(rel_path, state, importable_exts, source_exists);
    if let Some(owners) = dependency_index.get(rel_path) {
        targets.extend(owners.iter().cloned());
    }
    targets.sort();
    targets.dedup();
    targets
}

fn direct_event_targets(
    rel_path: &str,
    state: EventState,
    importable_exts: &HashSet<String>,
    mut source_exists: impl FnMut(&str) -> bool,
) -> Vec<String> {
    let mut targets = Vec::new();
    match classify_event(rel_path, importable_exts) {
        EventClass::Ignore => {}
        EventClass::Import(target) => {
            if state == EventState::Present {
                targets.push(target);
            }
        }
        EventClass::Sidecar(candidates) => {
            targets.extend(
                candidates
                    .into_iter()
                    .filter(|candidate| source_exists(candidate)),
            );
        }
    }
    targets.sort();
    targets.dedup();
    targets
}

/// Console label for a queued auto-import job.
fn auto_import_label(batch: &[String]) -> String {
    match batch {
        [single] => format!("Auto-import {}", asset_file_name(single)),
        many => format!("Auto-import {} assets", many.len()),
    }
}

fn asset_file_name(rel_path: &str) -> &str {
    rel_path.rsplit('/').next().unwrap_or(rel_path)
}

/// The completion message for a fully-successful batch.
fn completed_message(outcomes: &[ProjectImportOutcome]) -> String {
    match outcomes {
        [single] => format!("Auto-imported {}.", asset_file_name(&single.source_path)),
        many => format!("Auto-imported {} assets.", many.len()),
    }
}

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
mod tests {
    use super::*;

    fn exts(list: &[&str]) -> HashSet<String> {
        list.iter().map(|e| e.to_string()).collect()
    }

    #[test]
    fn debounce_collapses_burst_after_quiescence() {
        let mut debouncer = ImportDebouncer::new(Duration::from_millis(400));
        let t0 = Instant::now();
        for name in ["assets/a.fbx", "assets/b.png", "assets/c.gltf"] {
            debouncer.note(name.to_string(), t0);
        }
        // Not yet quiescent: nothing to import.
        assert_eq!(
            debouncer.next_batch(t0 + Duration::from_millis(200), false),
            None
        );
        // Quiescent: the whole burst becomes one sorted batch.
        assert_eq!(
            debouncer.next_batch(t0 + Duration::from_millis(400), false),
            Some(vec![
                "assets/a.fbx".to_string(),
                "assets/b.png".to_string(),
                "assets/c.gltf".to_string(),
            ])
        );
        // Drained: nothing left.
        assert_eq!(
            debouncer.next_batch(t0 + Duration::from_millis(800), false),
            None
        );
    }

    #[test]
    fn debounce_resets_on_repeated_events() {
        let mut debouncer = ImportDebouncer::new(Duration::from_millis(400));
        let t0 = Instant::now();
        debouncer.note("assets/a.fbx".to_string(), t0);
        // A second event resets the quiescence clock.
        debouncer.note("assets/a.fbx".to_string(), t0 + Duration::from_millis(300));
        // 400ms after the *first* event is only 100ms after the last: not ready.
        assert_eq!(
            debouncer.next_batch(t0 + Duration::from_millis(400), false),
            None
        );
        // 400ms after the last event: ready.
        assert_eq!(
            debouncer.next_batch(t0 + Duration::from_millis(700), false),
            Some(vec!["assets/a.fbx".to_string()])
        );
    }

    #[test]
    fn in_flight_worker_queues_batch_instead_of_spawning_second() {
        let mut debouncer = ImportDebouncer::new(Duration::from_millis(400));
        let t0 = Instant::now();
        debouncer.note("assets/a.fbx".to_string(), t0);
        let later = t0 + Duration::from_millis(400);
        // A worker is already in flight: the quiescent path is withheld...
        assert_eq!(debouncer.next_batch(later, true), None);
        // ...and stays pending, so once the slot frees it is picked up.
        assert_eq!(
            debouncer.next_batch(later, false),
            Some(vec!["assets/a.fbx".to_string()])
        );
    }

    #[test]
    fn deferred_dependency_events_replay_only_unhandled_owners() {
        let path = "assets/models/shared.bin".to_string();
        let mut deferred = DeferredDependencyEvents::default();
        deferred.defer_paths(
            [path.clone()],
            &BTreeSet::from(["assets/a.gltf".to_string()]),
        );
        let refreshed = HashMap::from([(
            path,
            vec!["assets/a.gltf".to_string(), "assets/b.gltf".to_string()],
        )]);

        assert_eq!(
            deferred.resolve_after_refresh(&refreshed),
            vec!["assets/b.gltf".to_string()]
        );
        assert!(deferred.resolve_after_refresh(&refreshed).is_empty());
    }

    #[test]
    fn later_direct_import_covers_an_earlier_deferred_event() {
        let path = "assets/models/shared.bin".to_string();
        let owner = "assets/model.gltf".to_string();
        let mut deferred = DeferredDependencyEvents::default();
        deferred.defer_paths([path.clone()], &BTreeSet::new());
        deferred.note_later_targets(&BTreeSet::from([owner.clone()]));
        let refreshed = HashMap::from([(path, vec![owner])]);

        assert!(deferred.resolve_after_refresh(&refreshed).is_empty());
    }

    #[test]
    fn deferred_dependency_events_remain_until_a_successful_refresh() {
        let path = "assets/models/missing.bin".to_string();
        let owner = "assets/model.gltf".to_string();
        let mut deferred = DeferredDependencyEvents::default();
        deferred.defer_paths([path.clone()], &BTreeSet::new());
        let mut current = HashMap::new();

        assert_eq!(
            apply_dependency_index_refresh(
                &mut current,
                &mut deferred,
                Err("temporary refresh failure".to_string()),
            ),
            Err("temporary refresh failure".to_string())
        );

        let refreshed = HashMap::from([(path, vec![owner.clone()])]);
        assert_eq!(
            apply_dependency_index_refresh(&mut current, &mut deferred, Ok(refreshed)),
            Ok(vec![owner])
        );
    }

    #[test]
    fn classify_fires_for_importable_extensions() {
        let importable = exts(&["fbx", "gltf", "glb", "obj", "png"]);
        assert_eq!(
            classify_event("assets/hero.fbx", &importable),
            EventClass::Import("assets/hero.fbx".to_string())
        );
        assert_eq!(
            classify_event("assets/textures/skin.PNG", &importable),
            EventClass::Import("assets/textures/skin.PNG".to_string())
        );
        // No importer for `.md`.
        assert_eq!(
            classify_event("assets/readme.md", &importable),
            EventClass::Ignore
        );
    }

    #[test]
    fn classify_routes_sidecars_to_model_source() {
        let importable = exts(&["fbx", "gltf", "glb", "obj"]);
        assert_eq!(
            classify_event("assets/hero.fbximport", &importable),
            EventClass::Sidecar(vec!["assets/hero.fbx".to_string()])
        );
        assert_eq!(
            classify_event("assets/hero.gltfimport", &importable),
            EventClass::Sidecar(vec![
                "assets/hero.gltf".to_string(),
                "assets/hero.glb".to_string()
            ])
        );
        assert_eq!(
            classify_event("assets/prop.objimport", &importable),
            EventClass::Sidecar(vec!["assets/prop.obj".to_string()])
        );
    }

    #[test]
    fn external_input_events_reimport_every_owner() {
        let importable = exts(&["gltf", "obj"]);
        let dependency_index = HashMap::from([(
            "assets/models/shared.bin".to_string(),
            vec![
                "assets/models/hero.gltf".to_string(),
                "assets/models/prop.obj".to_string(),
            ],
        )]);
        let expected = vec![
            "assets/models/hero.gltf".to_string(),
            "assets/models/prop.obj".to_string(),
        ];

        assert_eq!(
            event_import_targets(
                "assets/models/shared.bin",
                EventState::Present,
                &importable,
                &dependency_index,
                |_| false,
            ),
            expected
        );
        assert_eq!(
            event_import_targets(
                "assets/models/shared.bin",
                EventState::Removed,
                &importable,
                &dependency_index,
                |_| false,
            ),
            expected
        );
    }

    #[test]
    fn importable_external_input_reimports_itself_and_owners() {
        let importable = exts(&["gltf", "png"]);
        let dependency_index = HashMap::from([(
            "assets/textures/hero.png".to_string(),
            vec!["assets/models/hero.gltf".to_string()],
        )]);

        assert_eq!(
            event_import_targets(
                "assets/textures/hero.png",
                EventState::Present,
                &importable,
                &dependency_index,
                |_| false,
            ),
            vec![
                "assets/models/hero.gltf".to_string(),
                "assets/textures/hero.png".to_string(),
            ]
        );
    }

    #[test]
    fn removed_model_sidecar_reimports_existing_source() {
        let importable = exts(&["gltf", "glb"]);

        assert_eq!(
            event_import_targets(
                "assets/hero.gltfimport",
                EventState::Removed,
                &importable,
                &HashMap::new(),
                |candidate| candidate == "assets/hero.gltf",
            ),
            vec!["assets/hero.gltf".to_string()]
        );
    }

    #[test]
    fn removed_primary_source_is_not_queued_for_import() {
        let importable = exts(&["gltf"]);

        assert!(event_import_targets(
            "assets/hero.gltf",
            EventState::Removed,
            &importable,
            &HashMap::new(),
            |_| false,
        )
        .is_empty());
    }

    #[test]
    fn classify_ignores_cache_registry_temp_and_hidden() {
        let importable = exts(&["fbx", "png"]);
        for ignored in [
            "assets/.acacia-cache/imports/desktop/x.bin", // hidden cache dir
            "assets/hero.fbx.tmp",                        // editor temp
            "assets/hero.fbx~",                           // scratch
            "assets/.hidden.fbx",                         // dotfile
            "assets.registry",                            // registry artifact
            "assets/.DS_Store",                           // hidden OS file
        ] {
            assert_eq!(
                classify_event(ignored, &importable),
                EventClass::Ignore,
                "expected {ignored} to be ignored"
            );
        }
    }

    #[test]
    fn labels_and_messages_read_naturally() {
        assert_eq!(
            auto_import_label(&["assets/models/hero.fbx".to_string()]),
            "Auto-import hero.fbx"
        );
        assert_eq!(
            auto_import_label(&["a.fbx".to_string(), "b.png".to_string()]),
            "Auto-import 2 assets"
        );
        let single = vec![ProjectImportOutcome {
            asset_id: acacia_core::AssetId::new(),
            importer_id: "fbx".to_string(),
            source_path: "assets/models/hero.fbx".to_string(),
            skipped: false,
        }];
        assert_eq!(completed_message(&single), "Auto-imported hero.fbx.");
    }

    #[test]
    fn fingerprint_diff_reports_changed_added_and_removed_asset_ids() {
        let unchanged = AssetId::new();
        let changed = AssetId::new();
        let removed = AssetId::new();
        let added = AssetId::new();
        let entry = |id: AssetId, fingerprint: &str| {
            AssetEntry::new(id.to_string(), "asset", "Model", "assets/asset.glb")
                .with_import_fingerprint(fingerprint)
        };
        let before = vec![
            entry(unchanged, "same"),
            entry(changed, "old"),
            entry(removed, "old"),
        ];
        let after = vec![
            entry(unchanged, "same"),
            entry(changed, "new"),
            entry(added, "new"),
        ];

        let changes = imported_asset_changes(&before, &after);

        assert_eq!(changes.changed.len(), 2);
        assert!(changes.changed.contains(&changed));
        assert!(changes.changed.contains(&added));
        assert_eq!(changes.removed, vec![removed]);
    }

    #[test]
    fn fingerprint_tracker_is_idempotent_between_asset_refreshes() {
        let id = AssetId::new();
        let assets = vec![
            AssetEntry::new(id.to_string(), "asset", "Model", "assets/asset.glb")
                .with_import_fingerprint("first"),
        ];
        let mut tracker = ImportedAssetFingerprintTracker::new(&assets);

        assert!(tracker.update(&assets).is_empty());
        let reimported =
            vec![
                AssetEntry::new(id.to_string(), "asset", "Model", "assets/asset.glb")
                    .with_import_fingerprint("second"),
            ];
        assert_eq!(tracker.update(&reimported).changed, vec![id]);
        assert!(tracker.update(&reimported).is_empty());
    }

    #[test]
    fn fingerprint_diff_surfaces_a_disappearing_model_subasset_for_refresh() {
        let model_id = AssetId::new();
        let child_id = AssetId::new();
        let before = vec![
            AssetEntry::new(model_id.to_string(), "hero", "Model", "assets/hero.glb")
                .with_import_fingerprint("old-model"),
            AssetEntry::new(
                child_id.to_string(),
                "walk",
                "AnimationClip3D",
                "assets/hero.glb#animation/1.animclip",
            )
            .with_import_fingerprint("old-model"),
        ];
        let after = vec![
            AssetEntry::new(model_id.to_string(), "hero", "Model", "assets/hero.glb")
                .with_import_fingerprint("new-model"),
        ];

        let changes = imported_asset_changes(&before, &after);

        assert_eq!(changes.changed, vec![model_id]);
        assert_eq!(changes.removed, vec![child_id]);
    }
}

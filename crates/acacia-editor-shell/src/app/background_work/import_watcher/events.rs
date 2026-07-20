use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

use acacia_core::AssetId;
use acacia_editor::project::ProjectImportOutcome;
use acacia_editor::session::EditorJobId;
use acacia_editor::state::AssetEntry;

use super::MODEL_SIDECARS;

pub(super) type ImportDependencyIndex = HashMap<String, Vec<String>>;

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
        cancelled: bool,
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
pub(in crate::app::background_work) struct ImportedAssetChanges {
    pub(in crate::app::background_work) changed: Vec<AssetId>,
    pub(in crate::app::background_work) removed: Vec<AssetId>,
}

impl ImportedAssetChanges {
    pub(in crate::app::background_work) fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.removed.is_empty()
    }

    pub(in crate::app::background_work) fn extend(&mut self, other: Self) {
        self.changed.extend(other.changed);
        self.removed.extend(other.removed);
        self.changed.sort_by_key(ToString::to_string);
        self.changed.dedup();
        self.removed.sort_by_key(ToString::to_string);
        self.removed.dedup();
    }
}

pub(in crate::app::background_work) struct ImportedAssetFingerprintTracker {
    fingerprints: HashMap<AssetId, String>,
}

impl ImportedAssetFingerprintTracker {
    pub(in crate::app::background_work) fn new(assets: &[AssetEntry]) -> Self {
        Self {
            fingerprints: asset_fingerprints(assets),
        }
    }

    pub(in crate::app::background_work) fn update(
        &mut self,
        assets: &[AssetEntry],
    ) -> ImportedAssetChanges {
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

pub(super) fn asset_fingerprints(assets: &[AssetEntry]) -> HashMap<AssetId, String> {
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

pub(super) fn imported_asset_changes(
    before: &[AssetEntry],
    after: &[AssetEntry],
) -> ImportedAssetChanges {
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
pub(super) enum EventClass {
    Ignore,
    Import(String),
    Sidecar(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EventState {
    Present,
    Removed,
}

/// Per-path debounce map. Keys are project-relative paths (`assets/hero.fbx`).
pub(super) struct ImportDebouncer {
    window: Duration,
    pending: HashMap<String, Instant>,
}

impl ImportDebouncer {
    pub(super) fn new(window: Duration) -> Self {
        Self {
            window,
            pending: HashMap::new(),
        }
    }

    /// Record (or reset) an event for `path` seen at `at`.
    pub(super) fn note(&mut self, path: String, at: Instant) {
        self.pending.insert(path, at);
    }

    /// Remove and return the paths that have been quiescent (no event within the
    /// window) as of `now`, in deterministic (sorted) order.
    pub(super) fn take_quiescent(&mut self, now: Instant) -> Vec<String> {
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
    pub(super) fn next_batch(&mut self, now: Instant, in_flight: bool) -> Option<Vec<String>> {
        if in_flight {
            return None;
        }
        let batch = self.take_quiescent(now);
        (!batch.is_empty()).then_some(batch)
    }

    pub(super) fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    pub(super) fn pending_paths(&self) -> BTreeSet<String> {
        self.pending.keys().cloned().collect()
    }
}

#[derive(Default)]
pub(super) struct DeferredDependencyEvents {
    handled_after_event: BTreeMap<String, BTreeSet<String>>,
}

impl DeferredDependencyEvents {
    pub(super) fn defer_paths(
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

    pub(super) fn note_later_targets(&mut self, targets: &BTreeSet<String>) {
        for handled in self.handled_after_event.values_mut() {
            handled.extend(targets.iter().cloned());
        }
    }

    pub(super) fn resolve_after_refresh(&mut self, index: &ImportDependencyIndex) -> Vec<String> {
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

pub(super) fn apply_dependency_index_refresh(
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
pub(super) fn extension_of(rel_path: &str) -> Option<String> {
    let name = rel_path.rsplit('/').next().unwrap_or(rel_path);
    let (stem, ext) = name.rsplit_once('.')?;
    if stem.is_empty() {
        return None;
    }
    Some(ext.to_lowercase())
}

/// Replace a path's final extension (`hero.gltfimport` + `glb` -> `hero.glb`).
pub(super) fn replace_extension(rel_path: &str, new_ext: &str) -> String {
    match rel_path.rsplit_once('.') {
        Some((stem, _)) => format!("{stem}.{new_ext}"),
        None => format!("{rel_path}.{new_ext}"),
    }
}

/// Registry/output artifacts, hidden files, and editor temp / atomic-rename
/// scratch files that must never trigger an import.
pub(super) fn is_ignored_path(rel_path: &str) -> bool {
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
pub(super) fn classify_event(rel_path: &str, importable_exts: &HashSet<String>) -> EventClass {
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
pub(super) fn event_import_targets(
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

pub(super) fn direct_event_targets(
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
pub(super) fn auto_import_label(batch: &[String]) -> String {
    match batch {
        [single] => format!("Auto-import {}", asset_file_name(single)),
        many => format!("Auto-import {} assets", many.len()),
    }
}

pub(super) fn asset_file_name(rel_path: &str) -> &str {
    rel_path.rsplit('/').next().unwrap_or(rel_path)
}

/// The completion message for a fully-successful batch.
pub(super) fn completed_message(outcomes: &[ProjectImportOutcome]) -> String {
    match outcomes {
        [single] => format!("Auto-imported {}.", asset_file_name(&single.source_path)),
        many => format!("Auto-imported {} assets.", many.len()),
    }
}

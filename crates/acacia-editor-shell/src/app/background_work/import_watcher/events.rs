use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

use acacia_core::AssetId;
use acacia_editor::session::EditorJobId;
use acacia_editor::state::AssetEntry;
use acacia_import::{
    ArtifactChangeKind, ImportBatchCompletion, ImportBatchProgress, ImportOutcome,
    ProjectImportService,
};

pub(super) type ImportDependencyIndex = BTreeMap<String, Vec<String>>;

pub(super) fn importable_extensions_if_packages_changed(
    service: &ProjectImportService,
    project_dir: &Path,
    observed_manifest_bytes: &mut Vec<u8>,
) -> Result<Option<HashSet<String>>, String> {
    let manifest_bytes =
        std::fs::read(project_dir.join("acacia.toml")).map_err(|error| error.to_string())?;
    if manifest_bytes == *observed_manifest_bytes {
        return Ok(None);
    }
    *observed_manifest_bytes = manifest_bytes;
    service
        .reload_importers()
        .map_err(|error| error.to_string())?;
    let extensions = acacia_editor::project::project_importable_extensions(service)
        .map_err(|error| error.to_string())?
        .into_iter()
        .collect();
    Ok(Some(extensions))
}

/// A terminal outcome of the background worker, sent back to the UI thread and
/// drained by the viewport tick.
pub(super) enum ImportWorkerMessage {
    /// The worker began the batch. Flips the (queued) job to running.
    Started { job_id: EditorJobId, count: usize },
    Progress {
        job_id: EditorJobId,
        progress: ImportBatchProgress,
    },
    /// The worker finished the atomic batch.
    Completed {
        job_id: EditorJobId,
        completion: ImportBatchCompletion,
        dependency_index: Option<Result<ImportDependencyIndex, String>>,
    },
    DependencyIndexRefreshed {
        dependency_index: Result<ImportDependencyIndex, String>,
    },
    /// The worker itself failed catastrophically (e.g. it panicked). Distinct
    /// from a per-file failure, which travels in `Completed.failures`.
    Failed { job_id: EditorJobId, error: String },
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

pub(in crate::app::background_work) struct ImportedAssetActionTracker {
    action_digests: HashMap<AssetId, String>,
}

impl ImportedAssetActionTracker {
    pub(in crate::app::background_work) fn new(assets: &[AssetEntry]) -> Self {
        Self {
            action_digests: asset_action_digests(assets),
        }
    }

    pub(in crate::app::background_work) fn update(
        &mut self,
        assets: &[AssetEntry],
    ) -> ImportedAssetChanges {
        let next = asset_action_digests(assets);
        let mut changes = ImportedAssetChanges {
            changed: next
                .iter()
                .filter_map(|(id, digest)| {
                    (self.action_digests.get(id) != Some(digest)).then_some(*id)
                })
                .collect(),
            removed: self
                .action_digests
                .keys()
                .filter(|id| !next.contains_key(id))
                .copied()
                .collect(),
        };
        changes.changed.sort_by_key(ToString::to_string);
        changes.removed.sort_by_key(ToString::to_string);
        self.action_digests = next;
        changes
    }
}

pub(super) fn asset_action_digests(assets: &[AssetEntry]) -> HashMap<AssetId, String> {
    assets
        .iter()
        .filter_map(|asset| {
            asset
                .id
                .parse::<AssetId>()
                .ok()
                .map(|id| (id, asset.import_action_sha256.clone()))
        })
        .collect()
}

#[cfg(test)]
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
                .map(|id| (id, asset.import_action_sha256.as_str()))
        })
        .collect();
    let after: HashMap<AssetId, &str> = after
        .iter()
        .filter_map(|asset| {
            asset
                .id
                .parse::<AssetId>()
                .ok()
                .map(|id| (id, asset.import_action_sha256.as_str()))
        })
        .collect();
    let mut changes = ImportedAssetChanges {
        changed: after
            .iter()
            .filter_map(|(id, digest)| (before.get(id).copied() != Some(*digest)).then_some(*id))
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

pub(super) fn import_outcome_changes(outcomes: &[ImportOutcome]) -> ImportedAssetChanges {
    let mut changes = ImportedAssetChanges::default();
    for artifact in outcomes.iter().flat_map(|outcome| &outcome.artifacts) {
        match artifact.kind {
            ArtifactChangeKind::Added | ArtifactChangeKind::Updated => {
                changes.changed.push(artifact.asset_id);
            }
            ArtifactChangeKind::Removed => changes.removed.push(artifact.asset_id),
            ArtifactChangeKind::Unchanged => {}
        }
    }
    changes.changed.sort_by_key(ToString::to_string);
    changes.changed.dedup();
    changes.removed.sort_by_key(ToString::to_string);
    changes.removed.dedup();
    changes
}

/// How a filesystem event routes before analyzer-declared dependencies are
/// applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum EventClass {
    Ignore,
    Import(String),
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

    pub(super) fn forget(&mut self, path: &str) {
        self.pending
            .retain(|queued, _| !import_path_matches(queued, path));
    }

    pub(super) fn retain(&mut self, mut keep: impl FnMut(&str) -> bool) {
        self.pending.retain(|path, _| keep(path));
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
pub(super) struct HeldImportRetries {
    batches: Vec<HeldImportRetry>,
}

struct HeldImportRetry {
    paths: BTreeSet<String>,
    unavailable: BTreeSet<String>,
}

impl HeldImportRetries {
    #[cfg(test)]
    pub(super) fn hold(&mut self, paths: impl IntoIterator<Item = String>) {
        self.hold_with_unavailable(paths, std::iter::empty());
    }

    pub(super) fn hold_with_unavailable(
        &mut self,
        paths: impl IntoIterator<Item = String>,
        unavailable: impl IntoIterator<Item = String>,
    ) {
        let mut held = HeldImportRetry {
            paths: paths.into_iter().collect(),
            unavailable: unavailable.into_iter().collect(),
        };
        held.unavailable.retain(|path| held.paths.contains(path));
        if held.paths.is_empty() {
            return;
        }
        self.batches.retain(|batch| {
            if batch.paths.is_disjoint(&held.paths) {
                true
            } else {
                held.paths.extend(batch.paths.iter().cloned());
                held.unavailable.extend(batch.unavailable.iter().cloned());
                false
            }
        });
        self.batches.push(held);
    }

    pub(super) fn merge_if_intersects(&mut self, batch: Vec<String>) -> Vec<String> {
        let mut ready = batch.into_iter().collect::<BTreeSet<_>>();
        self.batches.retain(|held| {
            if held.paths.is_disjoint(&ready) {
                true
            } else if held.unavailable.is_empty() {
                ready.extend(held.paths.iter().cloned());
                false
            } else {
                ready.retain(|path| !held.unavailable.contains(path));
                true
            }
        });
        ready.into_iter().collect()
    }

    pub(super) fn mark_unavailable(&mut self, path: &str) {
        for batch in &mut self.batches {
            batch.unavailable.extend(
                batch
                    .paths
                    .iter()
                    .filter(|queued| import_path_matches(queued, path))
                    .cloned(),
            );
        }
    }

    pub(super) fn mark_available(&mut self, path: &str) {
        for batch in &mut self.batches {
            batch.unavailable.remove(path);
        }
    }

    pub(super) fn retain(&mut self, mut keep: impl FnMut(&str) -> bool) {
        for batch in &mut self.batches {
            batch.paths.retain(|path| keep(path));
            batch.unavailable.retain(|path| batch.paths.contains(path));
        }
        self.batches.retain(|batch| !batch.paths.is_empty());
    }
}

pub(super) fn import_path_matches(candidate: &str, path: &str) -> bool {
    candidate == path
        || candidate
            .strip_prefix(path)
            .is_some_and(|suffix| suffix.starts_with('/'))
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

/// Hidden files and editor temp / atomic-rename scratch files that must never
/// trigger an import.
pub(super) fn is_ignored_path(rel_path: &str) -> bool {
    let name = rel_path.rsplit('/').next().unwrap_or(rel_path);
    // Hidden files and any hidden directory in the watched asset tree.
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
) -> Vec<String> {
    if is_ignored_path(rel_path) {
        return Vec::new();
    }

    let mut targets = direct_event_targets(rel_path, state, importable_exts);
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
) -> Vec<String> {
    let mut targets = Vec::new();
    match classify_event(rel_path, importable_exts) {
        EventClass::Ignore => {}
        EventClass::Import(target) => {
            if state == EventState::Present {
                targets.push(target);
            }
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
pub(super) fn completed_message(outcomes: &[ImportOutcome]) -> String {
    match outcomes {
        [single] => format!("Auto-imported {}.", asset_file_name(&single.source_path)),
        many => format!("Auto-imported {} assets.", many.len()),
    }
}

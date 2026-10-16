use std::collections::{HashMap, HashSet};
use std::path::Path;

use acacia_core::AssetId;
use acacia_editor::file_stamp::FileStamp;
use acacia_editor::session::EditorJobId;
use acacia_editor::state::AssetEntry;
use acacia_import::{
    ArtifactChangeKind, ImportBatchCompletion, ImportBatchProgress, ImportFailure, ImportOutcome,
    ProjectImportService,
};

#[cfg(test)]
use super::pending::dependency_owners;
use super::pending::ImportDependencyIndex;

/// `acacia.toml` as the watcher last read it, with the stamp it was read
/// under, so a tick tells an unchanged manifest from its metadata alone.
pub(super) struct PackageManifest {
    stamp: FileStamp,
    pub(super) bytes: Vec<u8>,
}

impl PackageManifest {
    pub(super) fn read(project_dir: &Path) -> std::io::Result<Self> {
        let path = project_dir.join("acacia.toml");
        let stamp = FileStamp::of(&path);
        Ok(Self {
            stamp,
            bytes: read_manifest(&path)?,
        })
    }
}

pub(super) fn importable_extensions_if_packages_changed(
    service: &ProjectImportService,
    project_dir: &Path,
    observed: &mut PackageManifest,
) -> Result<Option<HashSet<String>>, String> {
    let path = project_dir.join("acacia.toml");
    let stamp = FileStamp::of(&path);
    if observed.stamp.vouches_for(&stamp) {
        return Ok(None);
    }
    let manifest_bytes = read_manifest(&path).map_err(|error| error.to_string())?;
    observed.stamp = stamp;
    if manifest_bytes == observed.bytes {
        return Ok(None);
    }
    observed.bytes = manifest_bytes;
    service
        .reload_importers()
        .map_err(|error| error.to_string())?;
    let extensions = acacia_editor::project::project_importable_extensions(service)
        .map_err(|error| error.to_string())?
        .into_iter()
        .collect();
    Ok(Some(extensions))
}

#[cfg(test)]
thread_local! {
    /// How many times this thread read a package manifest, for tests that
    /// count the reads idle ticks make.
    pub(super) static MANIFEST_READS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn read_manifest(path: &Path) -> std::io::Result<Vec<u8>> {
    #[cfg(test)]
    MANIFEST_READS.with(|reads| reads.set(reads.get() + 1));
    std::fs::read(path)
}

/// A terminal outcome of the background worker, sent back to the UI thread and
/// drained by the viewport tick.
pub(super) enum ImportWorkerMessage {
    /// The worker began the batch. Flips the (queued) job to running.
    Started {
        job_id: EditorJobId,
        count: usize,
    },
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
    ImportFailed {
        job_id: EditorJobId,
        failure: ImportFailure,
    },
    WorkerFailed {
        job_id: EditorJobId,
        error: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportedAssetChanges {
    pub changed: Vec<AssetId>,
    pub removed: Vec<AssetId>,
}

impl ImportedAssetChanges {
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.removed.is_empty()
    }

    pub fn extend(&mut self, other: Self) {
        self.changed.extend(other.changed);
        self.removed.extend(other.removed);
        self.changed.sort_by_key(ToString::to_string);
        self.changed.dedup();
        self.removed.sort_by_key(ToString::to_string);
        self.removed.dedup();
    }
}

pub struct ImportedAssetActionTracker {
    action_digests: HashMap<AssetId, String>,
}

impl ImportedAssetActionTracker {
    pub fn new(assets: &[AssetEntry]) -> Self {
        Self {
            action_digests: asset_action_digests(assets),
        }
    }

    pub fn update(&mut self, assets: &[AssetEntry]) -> ImportedAssetChanges {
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
    targets.extend(dependency_owners(dependency_index, rel_path).cloned());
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

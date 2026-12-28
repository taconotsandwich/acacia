use std::collections::HashSet;
use std::path::Path;

use acacia_editor::file_stamp::FileStamp;
use acacia_editor::session::EditorJobId;
use acacia_editor::state::ConsoleEntry;
use acacia_import::{ImportBatchCompletion, ImportBatchProgress, ImportFailure, ImportOutcome, ProjectImportService};

use super::pending::ImportDependencyIndex;
#[cfg(test)]
use super::pending::dependency_owners;

/// The project manifest as the watcher last read it, with the stamp it was read
/// under, so a tick tells an unchanged manifest from its metadata alone.
pub(super) struct PackageManifest {
    path: std::path::PathBuf,
    stamp: FileStamp,
    pub(super) bytes: Vec<u8>,
    /// The engine packages the manifest enabled when it last resolved.
    packages: Vec<String>,
}

fn find_manifest_path(project_dir: &Path) -> std::io::Result<std::path::PathBuf> {
    acacia_project::manifest::find_project_manifest(project_dir).map_err(|error| match error {
        acacia_project::manifest::ManifestError::IO(io) => io,
        acacia_project::manifest::ManifestError::NotFound(_) => {
            std::io::Error::new(std::io::ErrorKind::NotFound, error.to_string())
        }
        other => std::io::Error::other(other.to_string()),
    })
}

impl PackageManifest {
    pub(super) fn read(project_dir: &Path) -> std::io::Result<Self> {
        let path = find_manifest_path(project_dir)?;
        let stamp = FileStamp::of(&path);
        let bytes = read_manifest(&path)?;
        Ok(Self {
            path,
            stamp,
            packages: enabled_packages(&bytes).unwrap_or_default(),
            bytes,
        })
    }
}

/// How the project manifest changed since the watcher last read it.
pub(super) struct PackageManifestChange {
    /// The engine packages it enables changed, and with them the package
    /// editors the project runs.
    pub(super) packages_changed: bool,
}

/// Read the project manifest again when its path or stamp moved. `None` while
/// its path and bytes are what the watcher last read. A manifest that does not
/// resolve keeps the packages it last resolved to.
pub(super) fn package_manifest_change(
    project_dir: &Path,
    observed: &mut PackageManifest,
) -> std::io::Result<Option<PackageManifestChange>> {
    let path = find_manifest_path(project_dir)?;
    let stamp = FileStamp::of(&path);
    let path_changed = path != observed.path;
    if !path_changed && observed.stamp.vouches_for(&stamp) {
        return Ok(None);
    }
    let manifest_bytes = read_manifest(&path)?;
    observed.path = path;
    observed.stamp = stamp;
    if !path_changed && manifest_bytes == observed.bytes {
        return Ok(None);
    }
    let packages_changed = match enabled_packages(&manifest_bytes) {
        Some(packages) if packages != observed.packages => {
            observed.packages = packages;
            true
        }
        _ => false,
    };
    observed.bytes = manifest_bytes;
    Ok(Some(PackageManifestChange { packages_changed }))
}

/// The engine packages a manifest enables, with the packages they require.
fn enabled_packages(manifest: &[u8]) -> Option<Vec<String>> {
    let manifest = acacia_project::manifest::ProjectManifest::from_toml(std::str::from_utf8(manifest).ok()?).ok()?;
    Some(manifest.resolve_engine_packages().ok()?.enabled().to_vec())
}

/// Reload the project's importers and list the extensions they import.
pub(super) fn reload_importable_extensions(service: &ProjectImportService) -> Result<HashSet<String>, String> {
    service.reload_importers().map_err(|error| error.to_string())?;
    let extensions =
        acacia_editor::project::project_importable_extensions(service).map_err(|error| error.to_string())?;
    Ok(extensions.into_iter().collect())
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
    /// The import service imported nothing for a failed load; `entry` says
    /// why.
    FailedLoadSettled {
        job_id: EditorJobId,
        entry: ConsoleEntry,
    },
    WorkerFailed {
        job_id: EditorJobId,
        error: String,
    },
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
    if rel_path.split('/').any(|component| component.starts_with('.')) {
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

/// The label of a queued import job, which `verb` opens.
pub(super) fn import_label(verb: &str, batch: &[String]) -> String {
    match batch {
        [single] => format!("{verb} {}", asset_file_name(single)),
        many => format!("{verb} {} assets", many.len()),
    }
}

pub(super) fn asset_file_name(rel_path: &str) -> &str {
    rel_path.rsplit('/').next().unwrap_or(rel_path)
}

/// The completion message for a fully-successful batch.
pub(super) fn completed_message(outcomes: &[ImportOutcome], requested: bool) -> String {
    let verb = if requested { "Imported" } else { "Auto-imported" };
    match outcomes {
        [single] => format!("{verb} {}.", asset_file_name(&single.source_path)),
        many => format!("{verb} {} assets.", many.len()),
    }
}

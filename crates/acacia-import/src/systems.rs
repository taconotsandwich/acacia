use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use acacia_ecs::Res;
use acacia_loader::AssetServer;
use acacia_project::ignore::{ACACIA_IGNORE_FILE, ProjectIgnore};

use crate::pipeline::{
    ArtifactChangeKind, ImportBatchCancellation, ImportBatchCompletion, ImportOptions, ImportOutcome,
};
use crate::watcher::{AssetWatcher, watch_notify};
use crate::{ImportFailure, ProjectImportService};
use watch_notify::{
    EventKind,
    event::{ModifyKind, RenameMode},
};

/// System that polls the `AssetWatcher` for filesystem events and triggers
/// reloads for any modified or created assets tracked by the `ProjectImportService`.
///
/// Register this system in your app's `EarlyUpdate` phase after inserting
/// `AssetWatcher` and `ProjectImportService` as resources.
pub fn poll_watcher_system(watcher: Res<AssetWatcher>, service: Res<ProjectImportService>, server: Res<AssetServer>) {
    let mut changed = BTreeSet::new();
    let mut removed = Vec::new();
    for batch in watcher.drain() {
        match batch {
            Ok(events) => {
                for event in events {
                    if event.need_rescan() {
                        watcher.request_rescan();
                    }
                    match event.kind {
                        EventKind::Modify(ModifyKind::Name(RenameMode::Both)) => {
                            if let [before, after] = event.paths.as_slice() {
                                if is_acacia_ignore_file(before) || is_acacia_ignore_file(after) {
                                    watcher.request_rescan();
                                } else {
                                    removed.push(before.clone());
                                    changed.remove(before);
                                    if after.is_dir() {
                                        watcher.request_rescan();
                                    } else {
                                        changed.insert(after.clone());
                                    }
                                }
                            } else {
                                watcher.request_rescan();
                            }
                        }
                        EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(RenameMode::From)) => {
                            for path in &event.paths {
                                if is_acacia_ignore_file(path) {
                                    watcher.request_rescan();
                                    continue;
                                }
                                changed.remove(path);
                                removed.push(path.clone());
                            }
                        }
                        EventKind::Create(_) | EventKind::Modify(_) => {
                            for path in &event.paths {
                                if is_acacia_ignore_file(path) || path.is_dir() {
                                    watcher.request_rescan();
                                } else {
                                    changed.insert(path.clone());
                                }
                            }
                        }
                        EventKind::Any => watcher.request_rescan(),
                        _ => {}
                    }
                }
            }
            Err(errors) => {
                for error in errors {
                    tracing::error!(%error, "asset watcher lost filesystem changes; rescan scheduled");
                }
                watcher.request_rescan();
            }
        }
    }
    let rescan = watcher.take_due_rescan();
    if !removed.is_empty() || rescan {
        match missing_outputs(&service, &removed, rescan) {
            Ok(ids) => {
                for id in ids {
                    server.mark_missing(id);
                }
            }
            Err(error) => {
                tracing::error!(%error, "asset watcher reconciliation failed");
                watcher.retry_rescan();
                return;
            }
        }
    }
    let result = if rescan {
        if let Err(error) = watcher.rearm() {
            tracing::error!(%error, "asset watcher could not restore its watch; rescan retained");
            watcher.retry_rescan();
            return;
        }
        service.import_all()
    } else if changed.is_empty() {
        return;
    } else {
        let ignore = match ProjectIgnore::load(service.project_root()) {
            Ok(ignore) => ignore,
            Err(error) => {
                tracing::error!(%error, "asset watcher could not load .acaciaignore; rescan retained");
                watcher.retry_rescan();
                return;
            }
        };
        changed.retain(|path| !ignore.is_ignored(path, false));
        if changed.is_empty() {
            return;
        }
        import_changed_paths(&service, changed.into_iter().collect())
    };
    let outcomes = match result {
        Ok(outcomes) => outcomes,
        Err(error) => {
            tracing::error!(%error, "asset watcher import batch failed; rescan retained");
            watcher.retry_rescan();
            return;
        }
    };
    for outcome in outcomes {
        apply_import_outcome(&server, outcome);
    }
}

fn missing_outputs(
    service: &ProjectImportService,
    removed: &[PathBuf],
    rescan: bool,
) -> Result<HashSet<AssetId>, String> {
    let transaction = service.begin().map_err(|error| error.to_string())?;
    let removed = removed
        .iter()
        .map(|path| {
            if transaction.is_asset_dir(path) {
                Ok("assets".to_string())
            } else {
                transaction.registry_asset_path(path).map_err(|error| error.to_string())
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    collect_missing_outputs(
        service.project_root(),
        transaction.registry(),
        transaction.manifest(),
        &removed,
        rescan,
    )
}

fn is_acacia_ignore_file(path: &Path) -> bool {
    path.file_name().and_then(|name| name.to_str()) == Some(ACACIA_IGNORE_FILE)
}

fn collect_missing_outputs(
    project_root: &Path,
    registry: &acacia_asset::AssetRegistry,
    manifest: &acacia_asset::ImportManifest,
    removed: &[String],
    rescan: bool,
) -> Result<HashSet<AssetId>, String> {
    let ignore = ProjectIgnore::load(project_root).map_err(|error| error.to_string())?;
    let mut ids = HashSet::new();
    for entry in registry.all_entries() {
        if entry.key().scheme() != "project" {
            continue;
        }
        let path = entry.key().path_without_scheme();
        let deleted = removed
            .iter()
            .any(|parent| path == parent || path.strip_prefix(parent).is_some_and(|suffix| suffix.starts_with('/')));
        if !rescan && !deleted {
            continue;
        }
        // A remove followed by replacement may already have settled into an
        // existing file. Do not mark its unchanged imported output missing.
        let missing = ignore.is_ignored_relative(path, false)
            || match std::fs::metadata(project_root.join(path)) {
                Ok(metadata) => !metadata.is_file(),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
                Err(error) => return Err(format!("{path}: {error}")),
            };
        if missing {
            ids.insert(entry.id());
            if let Some(record) = manifest.get(entry.key()) {
                ids.extend(record.outputs.iter().map(|output| output.asset_id));
            }
        }
    }
    Ok(ids)
}

fn import_changed_paths(
    service: &ProjectImportService,
    paths: Vec<PathBuf>,
) -> Result<Vec<ImportOutcome>, ImportFailure> {
    let cancellation = ImportBatchCancellation::new();
    match service.import_files_with_progress(&paths, ImportOptions::default(), &cancellation, |_| {})? {
        ImportBatchCompletion::Published { outcomes, .. } => Ok(outcomes),
        ImportBatchCompletion::Cancelled => {
            unreachable!("a fresh watcher import cancellation token cannot be cancelled")
        }
    }
}

fn apply_import_outcome(server: &AssetServer, outcome: ImportOutcome) {
    for artifact in outcome.artifacts {
        match artifact.kind {
            ArtifactChangeKind::Added | ArtifactChangeKind::Updated => {
                let bytes = match std::fs::read(&artifact.output_path) {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        tracing::error!(
                            source_path = %outcome.source_path,
                            importer_id = %outcome.importer_id,
                            asset_id = %artifact.asset_id,
                            output_path = %artifact.output_path.display(),
                            %error,
                            "asset watcher could not read imported artifact"
                        );
                        continue;
                    }
                };
                server.request_reload(artifact.asset_id, bytes);
            }
            ArtifactChangeKind::Removed => server.mark_missing(artifact.asset_id),
            ArtifactChangeKind::Unchanged => {}
        }
    }
}

#[cfg(test)]
#[path = "tests/systems/mod.rs"]
mod tests;

use std::collections::BTreeSet;
use std::path::PathBuf;

use acacia_asset::AssetKey;
use acacia_ecs::Res;
use acacia_loader::AssetServer;

use crate::pipeline::{
    ArtifactChangeKind, ImportBatchCancellation, ImportBatchCompletion, ImportOptions,
    ImportOutcome,
};
use crate::watcher::{AssetWatcher, WatchEvent};
use crate::{ImportFailure, ProjectImportService};

/// System that polls the `AssetWatcher` for filesystem events and triggers
/// reloads for any modified or created assets tracked by the `ProjectImportService`.
///
/// Register this system in your app's `EarlyUpdate` phase after inserting
/// `AssetWatcher` and `ProjectImportService` as resources.
pub fn poll_watcher_system(
    watcher: Res<AssetWatcher>,
    service: Res<ProjectImportService>,
    server: Res<AssetServer>,
) {
    let events = watcher.drain();
    if events.is_empty() {
        return;
    }
    let mut changed = BTreeSet::new();
    let mut removed = Vec::new();
    for event in events {
        match event {
            WatchEvent::Modified(path) | WatchEvent::Created(path) => {
                changed.insert(path);
            }
            WatchEvent::Removed(path) => removed.push(path),
        }
    }

    let outcomes = if changed.is_empty() {
        Vec::new()
    } else {
        match import_changed_paths(&service, changed.into_iter().collect()) {
            Ok(outcomes) => outcomes,
            Err(error) => {
                tracing::error!(%error, "asset watcher import batch failed");
                return;
            }
        }
    };
    if !removed.is_empty() {
        let transaction = match service.begin() {
            Ok(transaction) => transaction,
            Err(error) => {
                tracing::error!(%error, "asset watcher could not inspect removed assets");
                return;
            }
        };
        for path in removed {
            let registry_path = match transaction.registry_asset_path(&path) {
                Ok(path) => path,
                Err(error) => {
                    tracing::error!(
                        source_path = %path.display(),
                        %error,
                        "asset watcher removal path is invalid"
                    );
                    continue;
                }
            };
            let source_key = AssetKey::project(&registry_path).ok();
            if let Some(record) = source_key
                .as_ref()
                .and_then(|source_key| transaction.manifest().get(source_key))
            {
                for output in &record.outputs {
                    server.mark_missing(output.asset_id);
                }
            } else if let Some(entry) = transaction.registry().lookup_by_path(&registry_path) {
                server.mark_missing(entry.id());
            }
        }
    }
    for outcome in outcomes {
        apply_import_outcome(&server, outcome);
    }
}

fn import_changed_paths(
    service: &ProjectImportService,
    paths: Vec<PathBuf>,
) -> Result<Vec<ImportOutcome>, ImportFailure> {
    let cancellation = ImportBatchCancellation::new();
    match service.import_files_with_progress(
        &paths,
        ImportOptions::default(),
        &cancellation,
        |_| {},
    )? {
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

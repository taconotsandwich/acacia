use acacia_asset::AssetKey;
use acacia_ecs::Res;
use acacia_loader::AssetServer;

use crate::pipeline::{ArtifactChangeKind, ImportOutcome};
use crate::watcher::{AssetWatcher, WatchEvent};
use crate::ProjectImportService;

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
    let attempted_import = events
        .iter()
        .any(|event| matches!(event, WatchEvent::Modified(_) | WatchEvent::Created(_)));
    let mut transaction = match service.begin() {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(%error, "asset watcher could not begin import batch");
            return;
        }
    };
    let mut outcomes = Vec::new();
    for event in events {
        match &event {
            WatchEvent::Modified(path) | WatchEvent::Created(path) => {
                let outcome = match transaction.import_file(path) {
                    Ok(outcome) => outcome,
                    Err(error) => {
                        tracing::error!(
                            source_path = %path.display(),
                            %error,
                            "asset watcher import failed"
                        );
                        continue;
                    }
                };
                outcomes.push(outcome);
            }
            WatchEvent::Removed(path) => {
                let registry_path = match transaction.registry_asset_path(path) {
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
    }
    if attempted_import {
        if let Err(error) = transaction.commit() {
            tracing::error!(%error, "asset watcher failed to publish import state");
            return;
        }
    } else {
        drop(transaction);
    }
    for outcome in outcomes {
        apply_import_outcome(&server, outcome);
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
mod tests {
    use std::path::PathBuf;

    use acacia_asset::hash_bytes;
    use acacia_core::AssetId;
    use acacia_loader::{AssetServer, HandleState, TextAsset, TextAssetLoader};

    use super::*;
    use crate::pipeline::ArtifactChange;

    #[test]
    fn applies_changes_for_every_recorded_artifact_path() {
        let test_dir =
            std::env::temp_dir().join(format!("acacia-import-system-artifacts-{}", AssetId::new()));
        std::fs::create_dir_all(&test_dir).expect("create test cache");
        let added_path = test_dir.join("added.custom");
        let updated_path = test_dir.join("updated.data");
        std::fs::write(&added_path, b"added").expect("write added artifact");
        std::fs::write(&updated_path, b"updated").expect("write updated artifact");

        let added_id = AssetId::new();
        let updated_id = AssetId::new();
        let removed_id = AssetId::new();
        let unchanged_id = AssetId::new();
        let mut server = AssetServer::new();
        server.register_loader(TextAssetLoader);
        let removed_handle = server.load_from_bytes::<TextAsset>(removed_id, b"old");

        apply_import_outcome(
            &server,
            ImportOutcome {
                asset_id: updated_id,
                importer_id: "test".to_string(),
                source_path: "assets/source.test".to_string(),
                executed: true,
                artifacts: vec![
                    change(ArtifactChangeKind::Added, added_id, added_path),
                    change(ArtifactChangeKind::Updated, updated_id, updated_path),
                    change(
                        ArtifactChangeKind::Removed,
                        removed_id,
                        PathBuf::from("removed.not-read"),
                    ),
                    change(
                        ArtifactChangeKind::Unchanged,
                        unchanged_id,
                        PathBuf::from("unchanged.not-read"),
                    ),
                ],
            },
        );

        let reloads = server.drain_reload_requests();
        assert_eq!(reloads.len(), 2);
        assert!(reloads
            .iter()
            .any(|reload| reload.asset_id == added_id && reload.new_bytes == b"added"));
        assert!(reloads
            .iter()
            .any(|reload| reload.asset_id == updated_id && reload.new_bytes == b"updated"));
        assert_eq!(removed_handle.state(), HandleState::Missing);

        std::fs::remove_dir_all(test_dir).ok();
    }

    fn change(kind: ArtifactChangeKind, asset_id: AssetId, output_path: PathBuf) -> ArtifactChange {
        ArtifactChange {
            kind,
            asset_id,
            subasset: None,
            type_name: "TextAsset".to_string(),
            output_path,
            object_sha256: hash_bytes(b"test artifact"),
            dependencies: Vec::new(),
        }
    }
}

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
mod tests {
    #[cfg(feature = "import-worker-fixtures")]
    use std::path::Path;
    use std::path::PathBuf;

    use acacia_asset::hash_bytes;
    #[cfg(feature = "import-worker-fixtures")]
    use acacia_asset::{ImportTarget, ProjectImportStore};
    use acacia_core::AssetId;
    #[cfg(feature = "import-worker-fixtures")]
    use acacia_import_protocol::WorkerInitialization;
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

    #[cfg(feature = "import-worker-fixtures")]
    #[test]
    fn changed_paths_import_as_one_atomic_selected_batch() {
        let project = tempfile::tempdir().expect("project tempdir");
        let project_root = project.path().canonicalize().expect("canonical project");
        let asset_dir = project_root.join("assets");
        std::fs::create_dir(&asset_dir).expect("create assets");
        let valid = asset_dir.join("valid.txt");
        let failing = asset_dir.join("failing.fail");
        std::fs::write(&valid, b"valid").expect("write valid source");
        std::fs::write(&failing, b"failing").expect("write failing source");
        let initialization = WorkerInitialization::new(
            "acacia-test-engine",
            ImportTarget::default(),
            vec![
                "acacia-core".to_string(),
                crate::worker::test_importers::PACKAGE_FAILING_AFTER_WRITE.to_string(),
            ],
            Vec::new(),
        )
        .expect("fixture initialization");
        let service = ProjectImportService::fixture(
            &project_root,
            &fixture_worker_path(),
            &initialization,
            crate::worker::WorkerPoolConfig::default(),
        )
        .expect("start fixture project service");

        import_changed_paths(&service, vec![valid, failing])
            .expect_err("one failed action rejects the whole selected batch");

        let snapshot = ProjectImportStore::open(&project_root).expect("open unchanged project");
        assert!(snapshot.generation_sha256().is_none());
        assert!(snapshot.registry().all_entries().is_empty());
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

    #[cfg(feature = "import-worker-fixtures")]
    fn fixture_worker_path() -> PathBuf {
        let executable = std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
            .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the fixture worker");
        let executable = Path::new(&executable);
        assert!(executable.is_absolute());
        executable
            .canonicalize()
            .expect("fixture worker path must exist")
    }
}

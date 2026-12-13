use std::collections::{HashMap, HashSet};

use acacia_asset::{ImportManifest, ImportRecord, ManifestOutput, ProjectImportWrite};
use acacia_core::AssetId;
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use super::failure::action_failure;
use super::resolution::{ResolvedImport, apply_record_to_registry};
use super::{ArtifactChange, ArtifactChangeKind, ImportOutcome, ImportPipeline};

impl ImportPipeline {
    pub(super) fn publish_resolved_import(&mut self, resolved: ResolvedImport) -> Result<ImportOutcome, ImportFailure> {
        let before_registry = self.registry.clone();
        let before_manifest = self.manifest.clone();
        let result = self.publish_resolved_import_inner(resolved);
        if result.is_err() {
            self.registry = before_registry;
            self.manifest = before_manifest;
        }
        result
    }

    /// The changes the published record holding `asset_id` makes to the
    /// record `baseline` holds for its source.
    pub(super) fn artifacts_since(&self, baseline: &ImportManifest, asset_id: AssetId) -> Vec<ArtifactChange> {
        let write = self
            .write
            .as_ref()
            .expect("ensure_write installed a project import transaction");
        let record = self
            .manifest
            .record_for_output(asset_id)
            .expect("a completed import action has a published record");
        compare_artifacts(
            baseline.get(record.action.primary().source_key()),
            &record.outputs,
            write,
        )
    }

    fn publish_resolved_import_inner(&mut self, resolved: ResolvedImport) -> Result<ImportOutcome, ImportFailure> {
        let _span = tracing::info_span!(
            target: "acacia::import",
            "import_publish_action",
            asset = %resolved.relative_path,
        )
        .entered();
        let ResolvedImport {
            source_path,
            asset_id,
            importer_id,
            relative_path,
            previous_record,
            record,
            prepared,
            executed,
            output_bytes: _,
            cache_hit: _,
        } = resolved;

        apply_record_to_registry(&mut self.registry, asset_id, &record).map_err(|error| {
            action_failure(
                &source_path,
                record.action.target(),
                &record.action,
                ImportFailurePhase::Publication,
                ImportFailureKind::StoreRejected,
                error,
            )
        })?;
        let source_key = record.action.primary().source_key().clone();
        let mut next_manifest = self.manifest.clone();
        next_manifest.upsert(record.clone()).map_err(|error| {
            action_failure(
                &source_path,
                record.action.target(),
                &record.action,
                ImportFailurePhase::Publication,
                ImportFailureKind::StoreRejected,
                error,
            )
        })?;
        let stored_record = next_manifest
            .get(&source_key)
            .expect("the candidate import record was inserted");
        let write = self
            .write
            .as_ref()
            .expect("ensure_write installed a project import transaction");
        let artifacts = compare_artifacts(previous_record.as_ref(), &stored_record.outputs, write);
        if let Some(prepared) = prepared {
            write.publish_savepoint(prepared).map_err(|error| {
                action_failure(
                    &source_path,
                    stored_record.action.target(),
                    &stored_record.action,
                    ImportFailurePhase::Publication,
                    ImportFailureKind::StoreRejected,
                    error,
                )
            })?;
        }
        self.manifest = next_manifest;

        Ok(ImportOutcome {
            asset_id,
            importer_id,
            source_path: relative_path,
            executed,
            artifacts,
        })
    }
}

fn compare_artifacts(
    previous: Option<&ImportRecord>,
    current: &[ManifestOutput],
    write: &ProjectImportWrite,
) -> Vec<ArtifactChange> {
    let previous_by_id: HashMap<AssetId, &ManifestOutput> = previous
        .into_iter()
        .flat_map(|record| record.outputs.iter())
        .map(|output| (output.asset_id, output))
        .collect();
    let current_ids = current.iter().map(|output| output.asset_id).collect::<HashSet<_>>();
    let mut changes = current
        .iter()
        .map(|output| {
            let kind = match previous_by_id.get(&output.asset_id) {
                None => ArtifactChangeKind::Added,
                Some(previous) if artifact_contents_equal(previous, output) => ArtifactChangeKind::Unchanged,
                Some(_) => ArtifactChangeKind::Updated,
            };
            artifact_change(kind, output, write)
        })
        .collect::<Vec<_>>();
    changes.extend(
        previous
            .into_iter()
            .flat_map(|record| record.outputs.iter())
            .filter(|output| !current_ids.contains(&output.asset_id))
            .map(|output| artifact_change(ArtifactChangeKind::Removed, output, write)),
    );
    changes.sort_by(|a, b| {
        a.asset_id
            .to_string()
            .cmp(&b.asset_id.to_string())
            .then_with(|| a.kind.cmp(&b.kind))
    });
    changes
}

pub(super) fn artifact_contents_equal(previous: &ManifestOutput, current: &ManifestOutput) -> bool {
    previous.asset_id == current.asset_id
        && previous.subasset == current.subasset
        && previous.type_name == current.type_name
        && previous.object_sha256 == current.object_sha256
        && previous.dependencies == current.dependencies
}

pub(super) fn artifact_change(
    kind: ArtifactChangeKind,
    output: &ManifestOutput,
    write: &ProjectImportWrite,
) -> ArtifactChange {
    ArtifactChange {
        kind,
        asset_id: output.asset_id,
        subasset: output.subasset.clone(),
        type_name: output.type_name.clone(),
        output_path: write.object_path(&output.object_sha256),
        object_sha256: output.object_sha256.clone(),
        dependencies: output.dependencies.clone(),
    }
}

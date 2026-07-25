use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetRegistry, AssetRegistryError, ImportActionIdentity, ImportAnalysis, ImportAnalyzeRequest,
    ImportExecuteRequest, ImportRecord, ImportResult, ManifestOutput, ProjectImportSavepoint,
    ProjectImportWrite,
};
use acacia_core::AssetId;
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use super::failure::{action_failure, inputs_changed_failure};
use super::{ArtifactChange, ArtifactChangeKind, ImportOutcome, ImportPipeline};
use crate::registry::ImporterRegistry;

pub(super) struct ImportExecution {
    pub(super) asset_id: AssetId,
    pub(super) importer_id: String,
    pub(super) relative_path: String,
    pub(super) analyze_request: ImportAnalyzeRequest,
    pub(super) analysis: ImportAnalysis,
    pub(super) action: ImportActionIdentity,
    pub(super) previous_record: Option<ImportRecord>,
}

pub(super) struct PendingImportExecution {
    source_path: PathBuf,
    execution: ImportExecution,
    request: ImportExecuteRequest,
    savepoint: ProjectImportSavepoint,
}

pub(super) struct ExecutedImport {
    pending: PendingImportExecution,
    import_result: ImportResult,
}

impl PendingImportExecution {
    pub(super) fn run(
        self,
        importer_registry: &ImporterRegistry,
    ) -> Result<ExecutedImport, ImportFailure> {
        let import_result =
            importer_registry.execute(&self.execution.importer_id, &self.request)?;
        Ok(ExecutedImport {
            pending: self,
            import_result,
        })
    }

    pub(super) fn task_panic_failure(&self) -> ImportFailure {
        action_failure(
            &self.source_path,
            self.execution.action.target(),
            &self.execution.action,
            ImportFailurePhase::Execution,
            ImportFailureKind::ImporterUnavailable,
            AssetRegistryError::Import("import coordinator execution task panicked".to_string()),
        )
    }
}

impl ImportPipeline {
    pub(super) fn prepare_import_execution(
        &self,
        path: &Path,
        execution: ImportExecution,
    ) -> Result<PendingImportExecution, ImportFailure> {
        let action = &execution.action;
        let savepoint = self
            .write
            .as_ref()
            .expect("ensure_write installed a project import transaction")
            .begin_savepoint()
            .map_err(|error| {
                action_failure(
                    path,
                    &self.target,
                    &action,
                    ImportFailurePhase::Publication,
                    ImportFailureKind::StoreRejected,
                    error,
                )
            })?;
        let savepoint_output_dir = savepoint.output_dir().to_str().ok_or_else(|| {
            action_failure(
                path,
                &self.target,
                &action,
                ImportFailurePhase::Publication,
                ImportFailureKind::StoreRejected,
                AssetRegistryError::Import(format!(
                    "import savepoint path {} is not UTF-8",
                    savepoint.output_dir().display()
                )),
            )
        })?;

        let request = ImportExecuteRequest::new(
            action.clone(),
            execution.analyze_request.source_path(),
            savepoint_output_dir,
            execution.analyze_request.asset_root(),
        )
        .map_err(AssetRegistryError::from)
        .map_err(|error| {
            action_failure(
                path,
                &self.target,
                &action,
                ImportFailurePhase::Analysis,
                ImportFailureKind::InvalidAction,
                error,
            )
        })?;
        Ok(PendingImportExecution {
            source_path: path.to_path_buf(),
            execution,
            request,
            savepoint,
        })
    }

    pub(super) fn publish_executed_import(
        &mut self,
        executed: ExecutedImport,
    ) -> Result<ImportOutcome, ImportFailure> {
        let before_registry = self.registry.clone();
        let before_manifest = self.manifest.clone();
        let result = self.publish_executed_import_inner(executed, &before_registry);
        if result.is_err() {
            self.registry = before_registry;
            self.manifest = before_manifest;
        }
        result
    }

    fn publish_executed_import_inner(
        &mut self,
        executed: ExecutedImport,
        before_registry: &AssetRegistry,
    ) -> Result<ImportOutcome, ImportFailure> {
        let ExecutedImport {
            pending,
            import_result,
        } = executed;
        let PendingImportExecution {
            source_path,
            execution,
            request,
            savepoint,
        } = pending;
        let ImportExecution {
            asset_id,
            importer_id,
            relative_path,
            analyze_request,
            analysis,
            action,
            previous_record,
        } = execution;
        let path = source_path.as_path();
        request
            .validate_result(&import_result)
            .map_err(AssetRegistryError::from)
            .map_err(|error| {
                action_failure(
                    path,
                    &self.target,
                    &action,
                    ImportFailurePhase::Execution,
                    ImportFailureKind::InvalidOutput,
                    error,
                )
            })?;
        if import_result.outputs.is_empty() {
            return Err(action_failure(
                path,
                &self.target,
                &action,
                ImportFailurePhase::Execution,
                ImportFailureKind::InvalidOutput,
                AssetRegistryError::Import(format!(
                    "importer produced no outputs for {}",
                    path.display()
                )),
            ));
        }

        let source_key = action.primary().source_key().clone();
        let source_subasset_prefix = format!("{}#", source_key.as_str());
        let prior_subasset_ids: HashSet<AssetId> = before_registry
            .all_entries()
            .iter()
            .filter_map(|entry| {
                entry
                    .key()
                    .as_str()
                    .starts_with(&source_subasset_prefix)
                    .then_some(entry.id())
            })
            .collect();

        let mut emitted_ids = HashSet::new();
        let mut staged_outputs = Vec::new();
        let mut pending_outputs = Vec::new();
        let mut primary_count = 0usize;
        for output in import_result.outputs {
            if !emitted_ids.insert(output.asset_id) {
                return Err(action_failure(
                    path,
                    &self.target,
                    &action,
                    ImportFailurePhase::Execution,
                    ImportFailureKind::InvalidOutput,
                    AssetRegistryError::Import(format!(
                        "importer produced asset {} more than once for {}",
                        output.asset_id,
                        path.display()
                    )),
                ));
            }

            match &output.subasset {
                None => {
                    primary_count += 1;
                    if output.asset_id != asset_id {
                        return Err(action_failure(
                            path,
                            &self.target,
                            &action,
                            ImportFailurePhase::Execution,
                            ImportFailureKind::InvalidOutput,
                            AssetRegistryError::Import(format!(
                                "primary output id {} does not match source id {}",
                                output.asset_id, asset_id
                            )),
                        ));
                    }
                    self.registry
                        .set_output_type(asset_id, output.type_name.clone())
                        .map_err(|error| {
                            action_failure(
                                path,
                                &self.target,
                                &action,
                                ImportFailurePhase::Execution,
                                ImportFailureKind::InvalidOutput,
                                error,
                            )
                        })?;
                }
                Some(fragment) => {
                    let expected_id = AssetId::subasset(asset_id, fragment);
                    if output.asset_id != expected_id {
                        return Err(action_failure(
                            path,
                            &self.target,
                            &action,
                            ImportFailurePhase::Execution,
                            ImportFailureKind::InvalidOutput,
                            AssetRegistryError::Import(format!(
                                "generated subasset '{fragment}' declared id {}, expected {}",
                                output.asset_id, expected_id
                            )),
                        ));
                    }
                    self.registry
                        .register_generated_subasset(asset_id, fragment, output.type_name.clone())
                        .map_err(|error| {
                            action_failure(
                                path,
                                &self.target,
                                &action,
                                ImportFailurePhase::Execution,
                                ImportFailureKind::InvalidOutput,
                                error,
                            )
                        })?;
                }
            }

            staged_outputs.push(PathBuf::from(&output.output_path));
            pending_outputs.push(output);
        }
        let prepared = savepoint.prepare(&staged_outputs).map_err(|error| {
            action_failure(
                path,
                &self.target,
                &action,
                ImportFailurePhase::Publication,
                ImportFailureKind::StoreRejected,
                error,
            )
        })?;
        let verified_analysis = self
            .importer_registry
            .analyze_action(&importer_id, &analyze_request)?;
        if verified_analysis != analysis {
            return Err(inputs_changed_failure(
                path,
                &action,
                format!(
                    "import declarations changed while importer `{importer_id}` executed for {}",
                    path.display()
                ),
            ));
        }
        let verified_action = self.importer_registry.materialize_analyzed_action(
            &importer_id,
            &analyze_request,
            &verified_analysis,
            &self.manifest,
        )?;
        if verified_action != action {
            return Err(action_failure(
                path,
                &self.target,
                &action,
                ImportFailurePhase::Evaluation,
                ImportFailureKind::InputsChanged,
                AssetRegistryError::Import(format!(
                    "import inputs changed while importer `{importer_id}` executed for {}",
                    path.display()
                )),
            ));
        }
        let outputs = pending_outputs
            .into_iter()
            .zip(prepared.outputs())
            .map(|(output, prepared_output)| ManifestOutput {
                asset_id: output.asset_id,
                subasset: output.subasset,
                type_name: output.type_name,
                object_sha256: prepared_output.object_sha256().clone(),
                dependencies: output.dependencies,
            })
            .collect::<Vec<_>>();

        if primary_count != 1 {
            return Err(action_failure(
                path,
                &self.target,
                &action,
                ImportFailurePhase::Execution,
                ImportFailureKind::InvalidOutput,
                AssetRegistryError::Import(format!(
                    "importer must produce exactly one primary output for {}; produced {}",
                    path.display(),
                    primary_count
                )),
            ));
        }
        for stale_id in prior_subasset_ids.difference(&emitted_ids) {
            let _ = self.registry.remove(*stale_id);
        }

        let record = ImportRecord { action, outputs };
        let record_action = record.action.clone();
        let mut next_manifest = self.manifest.clone();
        next_manifest.upsert(record).map_err(|error| {
            action_failure(
                path,
                &self.target,
                &record_action,
                ImportFailurePhase::Publication,
                ImportFailureKind::StoreRejected,
                error,
            )
        })?;
        let stored_record = next_manifest
            .get(&source_key)
            .expect("the candidate import record was inserted")
            .clone();
        let write = self
            .write
            .as_ref()
            .expect("ensure_write installed a project import transaction");
        let artifacts = compare_artifacts(previous_record.as_ref(), &stored_record.outputs, write);
        write.publish_savepoint(prepared).map_err(|error| {
            action_failure(
                path,
                &self.target,
                &stored_record.action,
                ImportFailurePhase::Publication,
                ImportFailureKind::StoreRejected,
                error,
            )
        })?;
        self.manifest = next_manifest;

        Ok(ImportOutcome {
            asset_id,
            importer_id,
            source_path: relative_path,
            executed: true,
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
    let current_ids: HashSet<AssetId> = current.iter().map(|output| output.asset_id).collect();
    let mut changes: Vec<ArtifactChange> = current
        .iter()
        .map(|output| {
            let kind = match previous_by_id.get(&output.asset_id) {
                None => ArtifactChangeKind::Added,
                Some(previous) if artifact_contents_equal(previous, output) => {
                    ArtifactChangeKind::Unchanged
                }
                Some(_) => ArtifactChangeKind::Updated,
            };
            artifact_change(kind, output, write)
        })
        .collect();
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

fn artifact_contents_equal(previous: &ManifestOutput, current: &ManifestOutput) -> bool {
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

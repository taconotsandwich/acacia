use std::path::Path;

use acacia_asset::{AssetRegistryError, ImportRecord};
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use super::execution::{artifact_change, ImportExecution, PendingImportExecution};
use super::failure::{action_failure, inputs_changed_failure, project_failure};
use super::planning::PlannedImport;
use super::{ArtifactChangeKind, ImportOptions, ImportOutcome, ImportPipeline};

pub(super) enum PlannedImportReadiness {
    Complete(ImportOutcome),
    Execute(PendingImportExecution),
}

impl ImportPipeline {
    pub fn import_all(&mut self) -> Result<Vec<ImportOutcome>, ImportFailure> {
        self.ensure_write().map_err(|error| {
            project_failure(
                &self.project_root,
                &self.target,
                ImportFailurePhase::Preparation,
                ImportFailureKind::StoreRejected,
                error,
            )
        })?;
        let before_registry = self.registry.clone();
        let before_manifest = self.manifest.clone();
        let result = self
            .plan_import_batch()
            .and_then(|plan| self.execute_import_batch(plan));
        if result.is_err() {
            self.registry = before_registry;
            self.manifest = before_manifest;
        }
        result
    }

    pub fn import_file(&mut self, path: &Path) -> Result<ImportOutcome, ImportFailure> {
        self.import_file_with_options(path, ImportOptions::default())
    }

    pub fn import_file_force(&mut self, path: &Path) -> Result<ImportOutcome, ImportFailure> {
        self.import_file_with_options(path, ImportOptions { force: true })
    }

    pub fn import_file_with_options(
        &mut self,
        path: &Path,
        options: ImportOptions,
    ) -> Result<ImportOutcome, ImportFailure> {
        self.ensure_write().map_err(|error| {
            project_failure(
                &self.project_root,
                &self.target,
                ImportFailurePhase::Preparation,
                ImportFailureKind::StoreRejected,
                error,
            )
        })?;
        let before_registry = self.registry.clone();
        let before_manifest = self.manifest.clone();
        let result = self
            .prepare_single_import(path)
            .and_then(|planned| self.import_planned_with_options(planned, options));
        if result.is_err() {
            self.registry = before_registry;
            self.manifest = before_manifest;
        }
        result
    }

    fn import_planned_with_options(
        &mut self,
        planned: PlannedImport,
        options: ImportOptions,
    ) -> Result<ImportOutcome, ImportFailure> {
        let before_registry = self.registry.clone();
        let before_manifest = self.manifest.clone();
        let result = self
            .prepare_planned_import(planned, options)
            .and_then(|readiness| match readiness {
                PlannedImportReadiness::Complete(outcome) => Ok(outcome),
                PlannedImportReadiness::Execute(pending) => {
                    let importer_registry = self.importer_registry.clone();
                    let executed = pending.run(&importer_registry)?;
                    self.publish_executed_import(executed)
                }
            });
        if result.is_err() {
            self.registry = before_registry;
            self.manifest = before_manifest;
        }
        result
    }

    pub(super) fn prepare_planned_import(
        &mut self,
        planned: PlannedImport,
        options: ImportOptions,
    ) -> Result<PlannedImportReadiness, ImportFailure> {
        let PlannedImport {
            path,
            asset_id,
            importer_id,
            relative_path,
            analyze_request,
            analysis: planned_analysis,
            planning_action,
            internal_dependencies,
        } = planned;
        let mut analysis = self
            .importer_registry
            .analyze_action(&importer_id, &analyze_request)?;
        if analysis != planned_analysis {
            return Err(inputs_changed_failure(
                &path,
                &planning_action,
                format!(
                    "import declarations changed after planning for {}",
                    path.display()
                ),
            ));
        }
        let mut action = self.importer_registry.materialize_analyzed_action(
            &importer_id,
            &analyze_request,
            &analysis,
            &self.manifest,
        )?;
        validate_internal_dependency_outputs(
            &path,
            &action,
            &internal_dependencies,
            &self.manifest,
        )?;
        let evaluation = self.importer_registry.evaluate_materialized_action(
            &path,
            action.clone(),
            &self.manifest,
            |record| self.recorded_outputs_are_valid(record),
        )?;
        let previous_record = self
            .manifest
            .get(evaluation.action().primary().source_key())
            .cloned();
        let skip_candidate = !options.force && evaluation.is_current();
        if skip_candidate {
            let revalidated_analysis = self
                .importer_registry
                .analyze_action(&importer_id, &analyze_request)?;
            if revalidated_analysis != analysis {
                return Err(inputs_changed_failure(
                    &path,
                    &action,
                    format!(
                        "import declarations changed during evaluation for {}",
                        path.display()
                    ),
                ));
            }
            let revalidated_action = self.importer_registry.materialize_analyzed_action(
                &importer_id,
                &analyze_request,
                &revalidated_analysis,
                &self.manifest,
            )?;
            validate_internal_dependency_outputs(
                &path,
                &revalidated_action,
                &internal_dependencies,
                &self.manifest,
            )?;
            let revalidated = self.importer_registry.evaluate_materialized_action(
                &path,
                revalidated_action,
                &self.manifest,
                |record| self.recorded_outputs_are_valid(record),
            )?;
            if revalidated.is_current() && revalidated.action() == &action {
                let record = previous_record.expect("skip requires an existing import record");
                let write = self
                    .write
                    .as_ref()
                    .expect("import state is loaded before artifact resolution");
                let artifacts = record
                    .outputs
                    .iter()
                    .map(|output| artifact_change(ArtifactChangeKind::Unchanged, output, write))
                    .collect::<Vec<_>>();
                return Ok(PlannedImportReadiness::Complete(ImportOutcome {
                    asset_id,
                    importer_id,
                    source_path: relative_path,
                    executed: false,
                    artifacts,
                }));
            }
            analysis = revalidated_analysis;
            action = revalidated.into_action();
        }

        let pending = self.prepare_import_execution(
            &path,
            ImportExecution {
                asset_id,
                importer_id,
                relative_path,
                analyze_request,
                analysis,
                action,
                previous_record,
            },
        )?;
        Ok(PlannedImportReadiness::Execute(pending))
    }

    pub(super) fn recorded_outputs_are_valid(
        &self,
        record: &ImportRecord,
    ) -> Result<bool, AssetRegistryError> {
        self.write
            .as_ref()
            .expect("import state is loaded before output validation")
            .record_outputs_are_valid(record)
    }
}

fn validate_internal_dependency_outputs(
    source_path: &Path,
    action: &acacia_asset::ImportActionIdentity,
    internal_dependencies: &[acacia_core::AssetId],
    manifest: &acacia_asset::ImportManifest,
) -> Result<(), ImportFailure> {
    for dependency in internal_dependencies {
        if manifest.output(*dependency).is_none() {
            return Err(action_failure(
                source_path,
                action.target(),
                action,
                ImportFailurePhase::Evaluation,
                ImportFailureKind::InvalidAction,
                AssetRegistryError::Import(format!(
                    "planned dependency {dependency} has no published output"
                )),
            ));
        }
    }
    Ok(())
}

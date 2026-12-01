use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use acacia_asset::{AssetRegistryError, ImportRecord};
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use super::execution::ImportExecution;
use super::failure::{FailingSource, action_failure, inputs_changed_failure, project_failure, source_failure};
use super::planning::PlannedImport;
use super::publication::artifact_change;
use super::resolution::{PendingImportExecution, prune_stale_subassets};
use super::{
    ArtifactChangeKind, ImportBatchCancellation, ImportBatchProgress, ImportBatchProgressReporter, ImportBatchRun,
    ImportOptions, ImportOutcome, ImportPipeline,
};

pub(super) enum PlannedImportReadiness {
    Complete { outcome: ImportOutcome, output_bytes: u64 },
    // Boxed: a pending execution carries the whole analyze request and action
    // identity, which dwarfs a finished outcome by an order of magnitude.
    Execute(Box<PendingImportExecution>),
}

impl ImportPipeline {
    pub(crate) fn import_all(&mut self) -> Result<Vec<ImportOutcome>, ImportFailure> {
        let cancellation = ImportBatchCancellation::new();
        let mut ignore = |_| {};
        let mut reporter = ImportBatchProgressReporter::new(&cancellation, &mut ignore);
        match self.import_all_with_progress(&mut reporter)? {
            ImportBatchRun::Completed(outcomes) => Ok(outcomes),
            ImportBatchRun::Cancelled => {
                unreachable!("a fresh import-all cancellation token cannot be cancelled")
            }
        }
    }

    pub(crate) fn import_all_with_progress(
        &mut self,
        reporter: &mut ImportBatchProgressReporter<'_>,
    ) -> Result<ImportBatchRun, ImportFailure> {
        self.import_batch_with_progress(None, ImportOptions::default(), reporter)
    }

    pub(crate) fn import_files_with_progress(
        &mut self,
        paths: &[PathBuf],
        options: ImportOptions,
        reporter: &mut ImportBatchProgressReporter<'_>,
    ) -> Result<ImportBatchRun, ImportFailure> {
        reporter.emit(ImportBatchProgress::Planning);
        if reporter.is_cancelled() {
            return Ok(ImportBatchRun::Cancelled);
        }
        let selected = self.canonical_selected_sources(paths)?;
        self.import_batch_after_planning_started(Some(&selected), options, reporter)
    }

    fn import_batch_with_progress(
        &mut self,
        selected: Option<&BTreeSet<PathBuf>>,
        options: ImportOptions,
        reporter: &mut ImportBatchProgressReporter<'_>,
    ) -> Result<ImportBatchRun, ImportFailure> {
        reporter.emit(ImportBatchProgress::Planning);
        if reporter.is_cancelled() {
            return Ok(ImportBatchRun::Cancelled);
        }
        self.import_batch_after_planning_started(selected, options, reporter)
    }

    fn import_batch_after_planning_started(
        &mut self,
        selected: Option<&BTreeSet<PathBuf>>,
        options: ImportOptions,
        reporter: &mut ImportBatchProgressReporter<'_>,
    ) -> Result<ImportBatchRun, ImportFailure> {
        self.ensure_write().map_err(|error| {
            project_failure(
                &self.project_root,
                &self.target,
                ImportFailurePhase::Preparation,
                ImportFailureKind::StoreRejected,
                error,
            )
        })?;
        self.active_batch.reset(self.action_cache.as_deref());
        let planning_started = Instant::now();
        let before_registry = self.registry.clone();
        let before_manifest = self.manifest.clone();
        let plan = {
            let _span = tracing::info_span!(target: "acacia::import", "import_planning").entered();
            match selected {
                Some(selected) => self.plan_selected_import_batch(selected, reporter),
                None => self.plan_import_batch(reporter),
            }
        };
        let result = plan.and_then(|plan| {
            if selected.is_some() {
                self.retain_selected_planning_state(&before_registry, &before_manifest, &plan);
            }
            self.active_batch.planning_ms = planning_started.elapsed().as_secs_f64() * 1000.0;
            reporter.emit(ImportBatchProgress::Planned {
                actions: plan.progress_actions(),
            });
            if reporter.is_cancelled() {
                return Ok(ImportBatchRun::Cancelled);
            }
            self.execute_import_batch(plan, options, reporter)
        });
        if !matches!(result, Ok(ImportBatchRun::Completed(_))) {
            self.registry = before_registry;
            self.manifest = before_manifest;
        }
        result
    }

    fn retain_selected_planning_state(
        &mut self,
        baseline_registry: &acacia_asset::AssetRegistry,
        baseline_manifest: &acacia_asset::ImportManifest,
        plan: &super::planning::ImportBatchPlan,
    ) {
        let baseline_ids = baseline_registry
            .all_entries()
            .iter()
            .map(acacia_asset::RegistryEntry::id)
            .collect::<HashSet<_>>();
        let retained_ids = plan.registered_asset_ids().collect::<HashSet<_>>();
        let remove = self
            .registry
            .all_entries()
            .iter()
            .map(acacia_asset::RegistryEntry::id)
            .filter(|id| !baseline_ids.contains(id) && !retained_ids.contains(id))
            .collect::<Vec<_>>();
        for id in remove {
            self.registry.remove(id);
        }

        self.manifest = baseline_manifest.clone();
        for source_key in plan.claimed_source_keys() {
            self.manifest.remove_source(source_key);
        }
    }

    fn canonical_selected_sources(&self, paths: &[PathBuf]) -> Result<BTreeSet<PathBuf>, ImportFailure> {
        paths
            .iter()
            .map(|path| {
                self.canonical_import_source(path).map_err(|error| {
                    let kind = match &error {
                        AssetRegistryError::Io(error) if error.kind() == std::io::ErrorKind::NotFound => {
                            ImportFailureKind::SourceNotFound
                        }
                        AssetRegistryError::Io(_) => ImportFailureKind::Io,
                        _ => ImportFailureKind::InvalidInput,
                    };
                    source_failure(
                        FailingSource::at(path),
                        &self.target,
                        ImportFailurePhase::Preparation,
                        kind,
                        error,
                    )
                })
            })
            .collect()
    }

    pub(crate) fn import_file(&mut self, path: &Path) -> Result<ImportOutcome, ImportFailure> {
        self.import_file_with_options(path, ImportOptions::default())
    }

    pub(crate) fn import_file_with_options(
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
        let selected = self.canonical_selected_sources(&[path.to_path_buf()])?;
        let canonical_path = selected
            .first()
            .expect("one selected import path canonicalizes to one path");
        let requested_source_path = self.relative_asset_path(canonical_path).map_err(|error| {
            source_failure(
                FailingSource::at(path),
                &self.target,
                ImportFailurePhase::Preparation,
                ImportFailureKind::InvalidInput,
                error,
            )
        })?;
        let requested_registry_path = self.registry_asset_path(canonical_path).map_err(|error| {
            source_failure(
                FailingSource::at(path),
                &self.target,
                ImportFailurePhase::Preparation,
                ImportFailureKind::InvalidInput,
                error,
            )
        })?;
        let requested_source_key = acacia_asset::AssetKey::project(&requested_registry_path).map_err(|error| {
            source_failure(
                FailingSource::at(path),
                &self.target,
                ImportFailurePhase::Preparation,
                ImportFailureKind::InvalidInput,
                AssetRegistryError::InvalidAssetKey(error.to_string()),
            )
        })?;
        if !self
            .authoritative_selected_source_keys(&selected)?
            .contains(&requested_source_key)
        {
            return Err(source_failure(
                FailingSource {
                    key: Some(&requested_source_key),
                    ..FailingSource::at(path)
                },
                &self.target,
                ImportFailurePhase::Preparation,
                ImportFailureKind::InvalidInput,
                AssetRegistryError::Import(format!(
                    "selected source `{}` is owned by another import action",
                    path.display()
                )),
            ));
        }
        let cancellation = ImportBatchCancellation::new();
        let mut ignore = |_| {};
        let mut reporter = ImportBatchProgressReporter::new(&cancellation, &mut ignore);
        let before_registry = self.registry.clone();
        let before_manifest = self.manifest.clone();
        let run = self.import_batch_with_progress(Some(&selected), options, &mut reporter)?;
        let ImportBatchRun::Completed(outcomes) = run else {
            unreachable!("a fresh single-file cancellation token cannot be cancelled");
        };
        if let Some(outcome) = outcomes
            .into_iter()
            .find(|outcome| outcome.source_path == requested_source_path)
        {
            return Ok(outcome);
        }
        self.registry = before_registry;
        self.manifest = before_manifest;
        Err(source_failure(
            FailingSource::at(path),
            &self.target,
            ImportFailurePhase::Evaluation,
            ImportFailureKind::InvalidAction,
            AssetRegistryError::Import(format!(
                "selected source `{}` is not a primary import action",
                path.display()
            )),
        ))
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
        let mut analysis = self.importer_registry.analyze_action(&importer_id, &analyze_request)?;
        if analysis != planned_analysis {
            return Err(inputs_changed_failure(
                &path,
                &planning_action,
                format!("import declarations changed after planning for {}", path.display()),
            ));
        }
        let mut action = self.importer_registry.materialize_analyzed_action(
            &importer_id,
            &analyze_request,
            &analysis,
            &self.manifest,
        )?;
        validate_internal_dependency_outputs(&path, &action, &internal_dependencies, &self.manifest)?;
        let evaluation =
            self.importer_registry
                .evaluate_materialized_action(&path, action.clone(), &self.manifest, |record| {
                    self.recorded_outputs_are_valid(record)
                })?;
        let previous_record = self.manifest.get(evaluation.action().primary().source_key()).cloned();
        let mut local_current = false;
        if !options.force && evaluation.is_current() {
            let revalidated_analysis = self.importer_registry.analyze_action(&importer_id, &analyze_request)?;
            if revalidated_analysis != analysis {
                return Err(inputs_changed_failure(
                    &path,
                    &action,
                    format!("import declarations changed during evaluation for {}", path.display()),
                ));
            }
            let revalidated_action = self.importer_registry.materialize_analyzed_action(
                &importer_id,
                &analyze_request,
                &revalidated_analysis,
                &self.manifest,
            )?;
            validate_internal_dependency_outputs(&path, &revalidated_action, &internal_dependencies, &self.manifest)?;
            let revalidated = self.importer_registry.evaluate_materialized_action(
                &path,
                revalidated_action,
                &self.manifest,
                |record| self.recorded_outputs_are_valid(record),
            )?;
            if revalidated.is_current() && revalidated.action() == &action {
                if self.action_cache.is_none() {
                    let record = previous_record
                        .as_ref()
                        .expect("skip requires an existing import record");
                    prune_stale_subassets(&mut self.registry, record);
                    let write = self
                        .write
                        .as_ref()
                        .expect("import state is loaded before artifact resolution");
                    let artifacts = record
                        .outputs
                        .iter()
                        .map(|output| artifact_change(ArtifactChangeKind::Unchanged, output, write))
                        .collect::<Vec<_>>();
                    let output_bytes = record
                        .outputs
                        .iter()
                        .map(|output| {
                            std::fs::metadata(write.object_path(&output.object_sha256))
                                .map(|meta| meta.len())
                                .unwrap_or(0)
                        })
                        .sum();
                    return Ok(PlannedImportReadiness::Complete {
                        outcome: ImportOutcome {
                            asset_id,
                            importer_id,
                            source_path: relative_path,
                            executed: false,
                            artifacts,
                        },
                        output_bytes,
                    });
                }
                local_current = true;
            } else {
                analysis = revalidated_analysis;
                action = revalidated.into_action();
            }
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
                local_current,
            },
            options.force,
        )?;
        Ok(PlannedImportReadiness::Execute(Box::new(pending)))
    }

    pub(super) fn recorded_outputs_are_valid(&self, record: &ImportRecord) -> Result<bool, AssetRegistryError> {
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
                AssetRegistryError::Import(format!("planned dependency {dependency} has no published output")),
            ));
        }
    }
    Ok(())
}

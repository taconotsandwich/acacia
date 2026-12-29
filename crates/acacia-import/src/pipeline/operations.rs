use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use acacia_asset::{AssetKey, AssetRegistryError, ImportManifest, ImportRecord};
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use super::execution::ImportExecution;
use super::failure::{FailingSource, action_failure, inputs_changed_failure, project_failure, source_failure};
use super::planning::PlannedImport;
use super::publication::artifact_change;
use super::resolution::{PendingImportExecution, prune_stale_subassets};
use super::retry::CacheRetry;
use super::scheduler::{BatchAttempt, CompletedImport};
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
        let retry = CacheRetry::new(self.cache_retry);
        self.import_batch_after_planning_started(Some(&selected), options, retry, reporter)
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
        let retry = CacheRetry::new(self.cache_retry);
        self.import_batch_after_planning_started(selected, options, retry, reporter)
    }

    /// Imports `source` again from source after one of its cached outputs
    /// failed to load with `failure`, together with every source that depends
    /// on it. A failure of that import carries `failure` as its first attempt.
    pub(crate) fn reimport_failed_load(
        &mut self,
        source: AssetKey,
        failure: ImportFailure,
    ) -> Result<Vec<ImportOutcome>, ImportFailure> {
        self.ensure_write().map_err(|error| {
            project_failure(
                &self.project_root,
                &self.target,
                ImportFailurePhase::Preparation,
                ImportFailureKind::StoreRejected,
                error,
            )
        })?;
        let selected = BTreeSet::from([self.project_root.join(source.path_without_scheme())]);
        let retry = CacheRetry::with_cleared(source, failure);
        let cancellation = ImportBatchCancellation::new();
        let mut ignore = |_| {};
        let mut reporter = ImportBatchProgressReporter::new(&cancellation, &mut ignore);
        match self.import_batch_after_planning_started(
            Some(&selected),
            ImportOptions::default(),
            retry,
            &mut reporter,
        )? {
            ImportBatchRun::Completed(outcomes) => Ok(outcomes),
            ImportBatchRun::Cancelled => {
                unreachable!("a fresh failed-load cancellation token cannot be cancelled")
            }
        }
    }

    fn import_batch_after_planning_started(
        &mut self,
        selected: Option<&BTreeSet<PathBuf>>,
        options: ImportOptions,
        retry: CacheRetry,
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
        let before_registry = self.registry.clone();
        let before_manifest = self.manifest.clone();
        let result = self.run_import_attempts(selected.cloned(), options, retry, reporter);
        if !matches!(result, Ok(ImportBatchRun::Completed(_))) {
            self.registry = before_registry;
            self.manifest = before_manifest;
        }
        result
    }

    /// Plans and runs the batch until an attempt completes every action. Each
    /// attempt after the first starts from what the earlier ones published,
    /// with the cache entries their stale failures read cleared; a selected
    /// batch also selects the cleared sources.
    fn run_import_attempts(
        &mut self,
        mut selected: Option<BTreeSet<PathBuf>>,
        options: ImportOptions,
        mut retry: CacheRetry,
        reporter: &mut ImportBatchProgressReporter<'_>,
    ) -> Result<ImportBatchRun, ImportFailure> {
        let mut first_manifest = None;
        let mut earlier = HashMap::<String, CompletedImport>::new();
        loop {
            let planning_started = Instant::now();
            let attempt_registry = self.registry.clone();
            let attempt_manifest = self.manifest.clone();
            let plan = {
                let _span = tracing::info_span!(target: "acacia::import", "import_planning").entered();
                match &selected {
                    Some(selected) => self.plan_selected_import_batch(selected, reporter),
                    None => self.plan_import_batch(reporter),
                }
            }?;
            if selected.is_some() {
                self.retain_selected_planning_state(&attempt_registry, &attempt_manifest, &plan);
            }
            let baseline = &*first_manifest.get_or_insert_with(|| self.manifest.clone());
            self.active_batch.planning_ms += planning_started.elapsed().as_secs_f64() * 1000.0;
            reporter.emit(ImportBatchProgress::Planned {
                actions: plan.progress_actions(),
            });
            if reporter.is_cancelled() {
                return Ok(ImportBatchRun::Cancelled);
            }
            match self.execute_import_batch(plan, options.clone(), &mut retry, reporter)? {
                BatchAttempt::Completed(completed) => {
                    let completed = self.merge_attempts(completed, earlier, baseline);
                    self.record_batch_report(&completed, retry.retried());
                    return Ok(ImportBatchRun::Completed(
                        completed.into_iter().map(|action| action.outcome).collect(),
                    ));
                }
                BatchAttempt::Cancelled => return Ok(ImportBatchRun::Cancelled),
                BatchAttempt::Stale { completed, stale } => {
                    for action in completed {
                        earlier.insert(action.outcome.source_path.clone(), action);
                    }
                    let cleared = retry.clear(stale);
                    if let Some(selected) = &mut selected {
                        selected.extend(
                            cleared
                                .iter()
                                .map(|source| self.project_root.join(source.path_without_scheme())),
                        );
                    }
                    reporter.emit(ImportBatchProgress::Retrying {
                        source_paths: cleared
                            .iter()
                            .map(|source| source.path_without_scheme().to_string())
                            .collect(),
                    });
                    if reporter.is_cancelled() {
                        return Ok(ImportBatchRun::Cancelled);
                    }
                }
            }
        }
    }

    /// The last attempt's actions, as the whole batch did them. An action an
    /// earlier attempt finished keeps that attempt's work when the last one
    /// found it current, and its artifact changes compare the published record
    /// with `baseline`, the manifest the first attempt started from.
    fn merge_attempts(
        &self,
        completed: Vec<CompletedImport>,
        mut earlier: HashMap<String, CompletedImport>,
        baseline: &ImportManifest,
    ) -> Vec<CompletedImport> {
        completed
            .into_iter()
            .map(|mut action| {
                let Some(earlier) = earlier.remove(&action.outcome.source_path) else {
                    return action;
                };
                if !action.outcome.executed {
                    action.outcome.executed = earlier.outcome.executed;
                    action.timing = earlier.timing;
                }
                action.outcome.artifacts = self.artifacts_since(baseline, action.outcome.asset_id);
                action
            })
            .collect()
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
        let ignore = self.load_project_ignore()?;
        paths
            .iter()
            .map(|path| {
                let canonical = self.canonical_import_source(path).map_err(|error| {
                    let kind = match &error {
                        AssetRegistryError::IO(error) if error.kind() == std::io::ErrorKind::NotFound => {
                            ImportFailureKind::SourceNotFound
                        }
                        AssetRegistryError::IO(_) => ImportFailureKind::IO,
                        _ => ImportFailureKind::InvalidInput,
                    };
                    source_failure(
                        FailingSource::at(path),
                        &self.target,
                        ImportFailurePhase::Preparation,
                        kind,
                        error,
                    )
                })?;
                if ignore.is_ignored(&canonical, false) {
                    return Err(source_failure(
                        FailingSource::at(path),
                        &self.target,
                        ImportFailurePhase::Preparation,
                        ImportFailureKind::InvalidInput,
                        AssetRegistryError::Import(format!(
                            "import source `{}` is ignored by .acaciaignore",
                            path.display()
                        )),
                    ));
                }
                Ok(canonical)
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
        cleared: bool,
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
        if !options.force && !cleared && evaluation.is_current() {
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
                let record = previous_record
                    .as_ref()
                    .expect("skip requires an existing import record");
                if self.action_cache.is_none() || record.action != action {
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
            cleared,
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

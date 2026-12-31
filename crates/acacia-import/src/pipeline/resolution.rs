use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use acacia_asset::{
    AssetKey, AssetRegistry, AssetRegistryError, ImportActionIdentity, ImportAnalysis, ImportAnalyzeRequest,
    ImportExecuteRequest, ImportManifest, ImportProgressSink, ImportRecord, ImportResult, ManifestOutput,
    ProjectImportPreparedSavepoint, ProjectImportSavepoint, Sha256Digest,
};
use acacia_core::AssetId;
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use super::current_source_key;
use super::execution::ImportExecution;
use super::failure::{action_failure, inputs_changed_failure};
use super::retry::{CacheRead, RunFailure};
use crate::action_cache::{ActionCacheError, ActionCacheTransport, CachedImport};
use crate::registry::ImporterRegistry;

pub(super) struct PendingImportExecution {
    pub(super) source_path: PathBuf,
    pub(super) execution: ImportExecution,
    pub(super) request: ImportExecuteRequest,
    pub(super) savepoint: ProjectImportSavepoint,
    pub(super) manifest: ImportManifest,
    pub(super) registry: AssetRegistry,
    pub(super) action_cache: Option<Arc<dyn ActionCacheTransport>>,
    pub(super) local_current: Option<LocalCurrentImport>,
    pub(super) force: bool,
}

pub(super) struct LocalCurrentImport {
    pub(super) record: ImportRecord,
    pub(super) object_paths: Vec<PathBuf>,
}

pub(super) struct ResolvedImport {
    pub(super) source_path: PathBuf,
    pub(super) asset_id: AssetId,
    pub(super) importer_id: String,
    pub(super) relative_path: String,
    pub(super) previous_record: Option<ImportRecord>,
    pub(super) record: ImportRecord,
    pub(super) prepared: Option<ProjectImportPreparedSavepoint>,
    pub(super) executed: bool,
    pub(super) output_bytes: u64,
    pub(super) cache_hit: bool,
}

impl PendingImportExecution {
    pub(super) fn run(
        mut self,
        importer_registry: &ImporterRegistry,
        progress: &mut dyn ImportProgressSink,
    ) -> Result<ResolvedImport, RunFailure> {
        let _span = tracing::info_span!(
            target: "acacia::import",
            "import_action",
            importer = %self.execution.importer_id,
            source = %self.execution.relative_path,
        )
        .entered();
        let cached = if self.force {
            None
        } else if let Some(action_cache) = &self.action_cache {
            action_cache
                .fetch(&self.execution.action, &self.manifest, self.savepoint.output_dir())
                .map_err(|error| {
                    let failure = action_failure(
                        &self.source_path,
                        self.execution.action.target(),
                        &self.execution.action,
                        ImportFailurePhase::Evaluation,
                        ImportFailureKind::StoreRejected,
                        AssetRegistryError::Import(format!("shared action cache fetch failed: {error}")),
                    );
                    RunFailure::reading_own(failure, error.is_stale_content())
                })?
        } else {
            None
        };

        match cached {
            Some(CachedImport { record, result }) => self.resolve(importer_registry, result, Some(record), false),
            None if !self.force && self.local_current.is_some() => {
                let local_current = self
                    .local_current
                    .take()
                    .expect("a checked local-current import is present");
                self.seed_local_current(importer_registry, local_current)
            }
            None => {
                let result = importer_registry
                    .execute(&self.execution.importer_id, &self.request, progress)
                    .map_err(|failure| self.execution_failure(failure))?;
                self.resolve(importer_registry, result, None, true)
            }
        }
    }

    /// A worker's execution failure, reading the published objects of the
    /// action's dependencies when the importer refused its inputs.
    fn execution_failure(&self, failure: ImportFailure) -> RunFailure {
        let refused_inputs = failure.phase() == ImportFailurePhase::Execution
            && matches!(
                failure.kind(),
                ImportFailureKind::ImporterRejected | ImportFailureKind::InvalidOutput
            );
        let dependencies = if refused_inputs {
            self.dependency_object_sources()
        } else {
            Vec::new()
        };
        RunFailure {
            failure: Box::new(failure),
            cache_read: (!dependencies.is_empty()).then_some(CacheRead::Dependencies(dependencies)),
        }
    }

    /// The sources whose published objects the request hands the importer.
    fn dependency_object_sources(&self) -> Vec<AssetKey> {
        let mut sources = self
            .execution
            .action
            .asset_dependencies()
            .iter()
            .filter(|dependency| dependency.object_sha256().is_some())
            .filter_map(|dependency| self.manifest.record_for_output(dependency.asset_id()))
            .map(|record| current_source_key(record, &self.registry))
            .collect::<Vec<_>>();
        sources.sort();
        sources.dedup();
        sources
    }

    fn resolve(
        self,
        importer_registry: &ImporterRegistry,
        import_result: ImportResult,
        cached_record: Option<ImportRecord>,
        executed: bool,
    ) -> Result<ResolvedImport, RunFailure> {
        let Self {
            source_path,
            execution,
            request,
            savepoint,
            manifest,
            mut registry,
            action_cache,
            local_current,
            force: _,
        } = self;
        let ImportExecution {
            asset_id,
            importer_id,
            relative_path,
            analyze_request,
            analysis,
            action,
            previous_record,
            local_current: _,
        } = execution;
        let invalid_output_phase = if executed {
            ImportFailurePhase::Execution
        } else {
            ImportFailurePhase::Evaluation
        };
        // A shared cache hit's result is the cache entry, so its invalid
        // output read the entry.
        let read_entry = cached_record.is_some();
        let invalid_output = |failure| RunFailure::reading_own(failure, read_entry);

        request
            .validate_result(&import_result)
            .map_err(AssetRegistryError::from)
            .map_err(|error| {
                invalid_output(action_failure(
                    &source_path,
                    action.target(),
                    &action,
                    invalid_output_phase,
                    ImportFailureKind::InvalidOutput,
                    error,
                ))
            })?;
        let staged_outputs = validate_result_outputs(asset_id, &import_result).map_err(|error| {
            invalid_output(action_failure(
                &source_path,
                action.target(),
                &action,
                invalid_output_phase,
                ImportFailureKind::InvalidOutput,
                error,
            ))
        })?;
        let output_bytes: u64 = staged_outputs
            .iter()
            .map(|output_path| std::fs::metadata(output_path).map(|meta| meta.len()).unwrap_or(0))
            .sum();
        let prepared = savepoint.prepare(&staged_outputs).map_err(|error| {
            action_failure(
                &source_path,
                action.target(),
                &action,
                ImportFailurePhase::Publication,
                ImportFailureKind::StoreRejected,
                error,
            )
        })?;

        verify_action_unchanged(
            importer_registry,
            &source_path,
            &importer_id,
            &analyze_request,
            &analysis,
            &action,
            &manifest,
        )?;

        let record_action = action.clone();
        let source_key = action.primary().source_key().clone();
        let mut paths_by_asset = HashMap::new();
        let outputs = import_result
            .outputs
            .into_iter()
            .zip(prepared.outputs())
            .zip(staged_outputs.iter())
            .map(|((output, prepared_output), staged_path)| {
                let object_sha256 = prepared_output.object_sha256().clone();
                paths_by_asset.insert(output.asset_id, (object_sha256.clone(), staged_path.clone()));
                ManifestOutput {
                    asset_id: output.asset_id,
                    subasset: output.subasset,
                    type_name: output.type_name,
                    object_sha256,
                    dependencies: output.dependencies,
                    references: output.references,
                }
            })
            .collect::<Vec<_>>();
        let raw_record = ImportRecord { action, outputs };

        apply_record_to_registry(&mut registry, asset_id, &raw_record).map_err(|error| {
            invalid_output(action_failure(
                &source_path,
                raw_record.action.target(),
                &raw_record.action,
                invalid_output_phase,
                ImportFailureKind::InvalidOutput,
                error,
            ))
        })?;
        let mut validated_manifest = manifest;
        validated_manifest.upsert(raw_record).map_err(|error| {
            invalid_output(action_failure(
                &source_path,
                record_action.target(),
                &record_action,
                invalid_output_phase,
                ImportFailureKind::InvalidOutput,
                error,
            ))
        })?;
        let record = validated_manifest
            .get(&source_key)
            .expect("the validated import record was inserted")
            .clone();
        let canonical_paths = canonical_output_paths(&record, &paths_by_asset).map_err(|error| {
            invalid_output(action_failure(
                &source_path,
                record.action.target(),
                &record.action,
                invalid_output_phase,
                ImportFailureKind::InvalidOutput,
                error,
            ))
        })?;

        let cache_hit = cached_record.is_some();
        if let Some(cached_record) = cached_record {
            if cached_record != record {
                return Err(invalid_output(action_failure(
                    &source_path,
                    record.action.target(),
                    &record.action,
                    ImportFailurePhase::Evaluation,
                    ImportFailureKind::InvalidOutput,
                    AssetRegistryError::Import(
                        "shared action cache record does not exactly match its objects".to_string(),
                    ),
                )));
            }
            if local_current.as_ref().is_some_and(|local| local.record != record) {
                return Err(invalid_output(action_failure(
                    &source_path,
                    record.action.target(),
                    &record.action,
                    ImportFailurePhase::Evaluation,
                    ImportFailureKind::InvalidOutput,
                    AssetRegistryError::Import(
                        "shared action cache hit does not exactly match the current local record".to_string(),
                    ),
                )));
            }
        } else if let Some(action_cache) = action_cache {
            action_cache
                .store(&record, &canonical_paths)
                .map_err(|error| store_failure(&source_path, &record.action, &error))?;
        }

        Ok(ResolvedImport {
            source_path,
            asset_id,
            importer_id,
            relative_path,
            previous_record,
            record,
            prepared: Some(prepared),
            executed,
            output_bytes,
            cache_hit,
        })
    }

    fn seed_local_current(
        self,
        importer_registry: &ImporterRegistry,
        local_current: LocalCurrentImport,
    ) -> Result<ResolvedImport, RunFailure> {
        let Self {
            source_path,
            execution,
            request: _,
            savepoint: _,
            manifest,
            mut registry,
            action_cache,
            local_current: _,
            force: _,
        } = self;
        let ImportExecution {
            asset_id,
            importer_id,
            relative_path,
            analyze_request,
            analysis,
            action,
            previous_record,
            local_current: _,
        } = execution;
        verify_action_unchanged(
            importer_registry,
            &source_path,
            &importer_id,
            &analyze_request,
            &analysis,
            &action,
            &manifest,
        )?;
        if local_current.record.action != action {
            return Err(inputs_changed_failure(
                &source_path,
                &action,
                "current local import record changed before shared-cache seeding",
            )
            .into());
        }
        apply_record_to_registry(&mut registry, asset_id, &local_current.record).map_err(|error| {
            RunFailure::reading_own(
                action_failure(
                    &source_path,
                    action.target(),
                    &action,
                    ImportFailurePhase::Evaluation,
                    ImportFailureKind::InvalidOutput,
                    error,
                ),
                true,
            )
        })?;
        let mut validated_manifest = manifest;
        validated_manifest
            .upsert(local_current.record.clone())
            .map_err(|error| {
                RunFailure::reading_own(
                    action_failure(
                        &source_path,
                        action.target(),
                        &action,
                        ImportFailurePhase::Evaluation,
                        ImportFailureKind::InvalidOutput,
                        error,
                    ),
                    true,
                )
            })?;
        let record = validated_manifest
            .get(action.primary().source_key())
            .expect("the current local import record was inserted")
            .clone();
        if record != local_current.record {
            return Err(RunFailure::reading_own(
                action_failure(
                    &source_path,
                    action.target(),
                    &action,
                    ImportFailurePhase::Evaluation,
                    ImportFailureKind::InvalidOutput,
                    AssetRegistryError::Import("current local import record is not canonical".to_string()),
                ),
                true,
            ));
        }
        let output_bytes: u64 = local_current
            .object_paths
            .iter()
            .map(|object_path| std::fs::metadata(object_path).map(|meta| meta.len()).unwrap_or(0))
            .sum();
        let action_cache = action_cache.expect("local-current cache seeding requires a configured transport");
        action_cache
            .store(&record, &local_current.object_paths)
            .map_err(|error| store_failure(&source_path, &action, &error))?;

        Ok(ResolvedImport {
            source_path,
            asset_id,
            importer_id,
            relative_path,
            previous_record,
            record,
            prepared: None,
            executed: false,
            output_bytes,
            cache_hit: false,
        })
    }

    pub(super) fn task_panic_failure(&self) -> ImportFailure {
        action_failure(
            &self.source_path,
            self.execution.action.target(),
            &self.execution.action,
            ImportFailurePhase::Execution,
            ImportFailureKind::ImporterUnavailable,
            AssetRegistryError::Import("import coordinator resolution task panicked".to_string()),
        )
    }
}

/// A shared cache store failure. An entry already there with other content
/// was written under the same action identity, so the local import and that
/// entry disagree about what the action produces.
fn store_failure(source_path: &Path, action: &ImportActionIdentity, error: &ActionCacheError) -> RunFailure {
    let failure = action_failure(
        source_path,
        action.target(),
        action,
        ImportFailurePhase::Publication,
        ImportFailureKind::StoreRejected,
        AssetRegistryError::Import(format!("shared action cache store failed: {error}")),
    );
    RunFailure::reading_own(
        failure,
        matches!(error, ActionCacheError::ImmutableContentMismatch { .. }),
    )
}

fn verify_action_unchanged(
    importer_registry: &ImporterRegistry,
    source_path: &Path,
    importer_id: &str,
    analyze_request: &ImportAnalyzeRequest,
    analysis: &ImportAnalysis,
    action: &ImportActionIdentity,
    manifest: &ImportManifest,
) -> Result<(), ImportFailure> {
    let verified_analysis = importer_registry.analyze_action(importer_id, analyze_request)?;
    if &verified_analysis != analysis {
        return Err(inputs_changed_failure(
            source_path,
            action,
            format!(
                "import declarations changed while resolving importer `{importer_id}` for {}",
                source_path.display()
            ),
        ));
    }
    let verified_action =
        importer_registry.materialize_analyzed_action(importer_id, analyze_request, &verified_analysis, manifest)?;
    if &verified_action != action {
        return Err(action_failure(
            source_path,
            action.target(),
            action,
            ImportFailurePhase::Evaluation,
            ImportFailureKind::InputsChanged,
            AssetRegistryError::Import(format!(
                "import inputs changed while resolving importer `{importer_id}` for {}",
                source_path.display()
            )),
        ));
    }
    Ok(())
}

fn canonical_output_paths(
    record: &ImportRecord,
    paths_by_asset: &HashMap<AssetId, (Sha256Digest, PathBuf)>,
) -> Result<Vec<PathBuf>, AssetRegistryError> {
    if paths_by_asset.len() != record.outputs.len() {
        return Err(AssetRegistryError::Import(
            "resolved output paths do not exactly match the canonical import record".to_string(),
        ));
    }
    record
        .outputs
        .iter()
        .map(|output| {
            let Some((object_sha256, path)) = paths_by_asset.get(&output.asset_id) else {
                return Err(AssetRegistryError::Import(format!(
                    "canonical output {} has no resolved object path",
                    output.asset_id
                )));
            };
            if object_sha256 != &output.object_sha256 {
                return Err(AssetRegistryError::Import(format!(
                    "canonical output {} does not match its resolved object digest",
                    output.asset_id
                )));
            }
            Ok(path.clone())
        })
        .collect()
}

fn validate_result_outputs(
    asset_id: AssetId,
    import_result: &ImportResult,
) -> Result<Vec<PathBuf>, AssetRegistryError> {
    if import_result.outputs.is_empty() {
        return Err(AssetRegistryError::Import("importer produced no outputs".to_string()));
    }

    let mut emitted_ids = HashSet::new();
    let mut primary_count = 0usize;
    let mut staged_outputs = Vec::with_capacity(import_result.outputs.len());
    for output in &import_result.outputs {
        if !emitted_ids.insert(output.asset_id) {
            return Err(AssetRegistryError::Import(format!(
                "importer produced asset {} more than once",
                output.asset_id
            )));
        }
        match &output.subasset {
            None => {
                primary_count += 1;
                if output.asset_id != asset_id {
                    return Err(AssetRegistryError::Import(format!(
                        "primary output id {} does not match source id {}",
                        output.asset_id, asset_id
                    )));
                }
            }
            Some(fragment) => {
                let expected_id = AssetId::subasset(asset_id, fragment);
                if output.asset_id != expected_id {
                    return Err(AssetRegistryError::Import(format!(
                        "generated subasset '{fragment}' declared id {}, expected {}",
                        output.asset_id, expected_id
                    )));
                }
            }
        }
        staged_outputs.push(PathBuf::from(&output.output_path));
    }
    if primary_count != 1 {
        return Err(AssetRegistryError::Import(format!(
            "importer must produce exactly one primary output; produced {primary_count}"
        )));
    }
    Ok(staged_outputs)
}

pub(super) fn apply_record_to_registry(
    registry: &mut AssetRegistry,
    asset_id: AssetId,
    record: &ImportRecord,
) -> Result<(), AssetRegistryError> {
    for output in &record.outputs {
        match &output.subasset {
            None => registry.set_output_type(asset_id, output.type_name.clone())?,
            Some(fragment) => {
                registry.register_generated_subasset(asset_id, fragment, output.type_name.clone())?;
            }
        }
    }
    prune_stale_subassets(registry, record);
    Ok(())
}

pub(super) fn prune_stale_subassets(registry: &mut AssetRegistry, record: &ImportRecord) {
    let source_subasset_prefix = format!("{}#", record.action.primary().source_key().as_str());
    let prior_subasset_ids = registry
        .all_entries()
        .iter()
        .filter_map(|entry| {
            entry
                .key()
                .as_str()
                .starts_with(&source_subasset_prefix)
                .then_some(entry.id())
        })
        .collect::<HashSet<_>>();
    let emitted_ids = record
        .outputs
        .iter()
        .map(|output| output.asset_id)
        .collect::<HashSet<_>>();

    for stale_id in prior_subasset_ids.difference(&emitted_ids) {
        let _ = registry.remove(*stale_id);
    }
}

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use acacia_asset::{
    hash_file, import_record_outputs_are_valid, AssetKey, AssetRegistryError, DependencySnapshot,
    ImportContext, ImportManifest, ImportRecord, ImportResult, ManifestOutput,
};
use acacia_core::AssetId;

use super::cache_rollback::CacheWriteTransaction;
use super::fingerprint::{compose_importer_fingerprint_salt, compute_fingerprint};
use super::paths::source_path_from_registry_path;
use super::{ArtifactChange, ArtifactChangeKind, ImportOptions, ImportOutcome, ImportPipeline};

impl ImportPipeline {
    pub fn import_all(&mut self) -> Result<Vec<ImportOutcome>, AssetRegistryError> {
        self.ensure_writer_lease()?;
        let importable_files = self.discover_importable_files()?;

        for file_path in &importable_files {
            let registry_path = self.registry_asset_path(file_path);
            if self.registry.lookup_by_path(&registry_path).is_none() {
                self.registry.register_with_type(
                    &registry_path,
                    acacia_asset::asset_type_for_path(&registry_path),
                )?;
            }
        }

        let mut outcomes = Vec::new();
        let mut changed_assets = HashSet::new();
        for file_path in importable_files {
            let outcome = self.import_file(&file_path)?;
            changed_assets.extend(outcome.changed_asset_ids());
            outcomes.push(outcome);
        }

        let propagation_sources =
            ordered_propagation_sources(&self.manifest, &changed_assets, &self.target.cache_key());
        for source in propagation_sources {
            let triggered = self
                .manifest
                .get_for_profile(&source, &self.target.cache_key())
                .is_some_and(|record| {
                    record.outputs.iter().any(|output| {
                        output
                            .dependencies
                            .iter()
                            .any(|dependency| changed_assets.contains(dependency))
                    })
                });
            if !triggered {
                continue;
            }
            let Some(relative_path) = source_path_from_registry_path(&source) else {
                continue;
            };
            let source_path = self.asset_dir.join(relative_path);
            if !source_path.is_file() {
                continue;
            }
            let outcome = self.import_file_force(&source_path)?;
            changed_assets.extend(outcome.changed_asset_ids());
            outcomes.push(outcome);
        }

        Ok(outcomes)
    }

    pub fn import_file(&mut self, path: &Path) -> Result<ImportOutcome, AssetRegistryError> {
        self.import_file_with_options(path, ImportOptions::default())
    }

    pub fn import_file_force(&mut self, path: &Path) -> Result<ImportOutcome, AssetRegistryError> {
        self.import_file_with_options(
            path,
            ImportOptions {
                force: true,
                importer_id: None,
            },
        )
    }

    pub fn import_file_with_options(
        &mut self,
        path: &Path,
        options: ImportOptions,
    ) -> Result<ImportOutcome, AssetRegistryError> {
        self.ensure_writer_lease()?;
        let importer_id = self.select_importer(path, options.importer_id.as_deref())?;
        let relative_path = self.relative_asset_path(path);
        let registry_path = self.registry_asset_path(path);
        let (metadata, settings, analysis, source_salt) = {
            let importer = self.importer_by_id(&importer_id)?;
            let metadata = importer.metadata();
            let schema = importer.settings_schema();
            let settings = schema.defaults();
            schema.validate(&settings).map_err(|error| {
                AssetRegistryError::Import(format!(
                    "importer '{}' has invalid default settings: {error}",
                    metadata.id
                ))
            })?;
            let analysis = importer.analyze(path, &self.asset_dir, &settings)?;
            let source_salt = importer.fingerprint_salt(path)?;
            (metadata, settings, analysis, source_salt)
        };
        let identity_salt = compose_importer_fingerprint_salt(&metadata, &source_salt);
        let preflight = compute_fingerprint(
            path,
            &analysis.fingerprint_inputs,
            &identity_salt,
            &self.target,
        )?;

        let before_registry = self.registry.clone();
        let before_manifest = self.manifest.clone();
        let asset_id = match self.registry.lookup_by_path(&registry_path) {
            Some(entry) => entry.id,
            None => self.registry.register_with_type(
                &registry_path,
                acacia_asset::asset_type_for_path(&registry_path),
            )?,
        };
        let previous_record = self
            .manifest
            .get_for_profile(&registry_path, &self.target.cache_key())
            .cloned();

        let previous_outputs_valid = match previous_record.as_ref() {
            Some(record) => self.recorded_outputs_are_valid(record)?,
            None => false,
        };
        if !options.force
            && !self.manifest.needs_reimport(
                &registry_path,
                &self.target.cache_key(),
                &metadata.id,
                &metadata.algorithm_version,
                &preflight.value,
            )
            && previous_record.as_ref().is_some_and(|record| {
                self.primary_output_matches(record, asset_id)
                    && self.dependency_snapshots_match(record)
            })
            && previous_outputs_valid
        {
            let record = previous_record.expect("skip requires an existing import record");
            return Ok(ImportOutcome {
                asset_id,
                importer_id,
                source_path: relative_path,
                executed: false,
                artifacts: record
                    .outputs
                    .iter()
                    .map(|output| artifact_change(ArtifactChangeKind::Unchanged, output))
                    .collect(),
            });
        }

        let result = (|| {
            let cache_transaction =
                CacheWriteTransaction::new(&self.cache_dir, &self.target.cache_key())?;
            let target_cache_dir = cache_transaction
                .output_root()
                .join(self.target.cache_key());
            std::fs::create_dir_all(&target_cache_dir)?;

            let mut ctx = ImportContext {
                asset_id,
                source_path: path.to_string_lossy().to_string(),
                cache_dir: cache_transaction
                    .output_root()
                    .to_string_lossy()
                    .to_string(),
                dependencies: Vec::new(),
                asset_dir: Some(self.asset_dir.to_string_lossy().to_string()),
                source_relative_path: Some(relative_path.clone()),
                asset_ids_by_path: self.asset_ids_by_path(),
                fingerprint_inputs: analysis.fingerprint_inputs,
                settings,
                target: self.target.clone(),
            };

            let import_result: ImportResult =
                self.importer_by_id(&importer_id)?.import(&mut ctx)?;
            if import_result.outputs.is_empty() {
                return Err(AssetRegistryError::Import(format!(
                    "importer produced no outputs for {}",
                    path.display()
                )));
            }

            let final_fingerprint =
                compute_fingerprint(path, &ctx.fingerprint_inputs, &identity_salt, &self.target)?;
            let source_key = AssetKey::project(&registry_path)
                .map_err(|error| AssetRegistryError::InvalidAssetKey(error.to_string()))?;
            let source_subasset_prefix = format!("{}#", source_key.as_str());
            let prior_subasset_ids: HashSet<AssetId> = before_registry
                .all_entries()
                .iter()
                .filter_map(|entry| {
                    entry
                        .key
                        .as_ref()
                        .is_some_and(|key| key.as_str().starts_with(&source_subasset_prefix))
                        .then_some(entry.id)
                })
                .collect();

            let mut emitted_ids = HashSet::new();
            let mut final_output_paths = HashSet::new();
            let mut staged_outputs = Vec::new();
            let mut outputs = Vec::new();
            let mut primary_count = 0usize;
            for output in import_result.outputs {
                if !emitted_ids.insert(output.asset_id) {
                    return Err(AssetRegistryError::Import(format!(
                        "importer produced asset {} more than once for {}",
                        output.asset_id,
                        path.display()
                    )));
                }

                let output_registry_path = match &output.subasset {
                    None => {
                        primary_count += 1;
                        if output.asset_id != asset_id {
                            return Err(AssetRegistryError::Import(format!(
                                "primary output id {} does not match source id {}",
                                output.asset_id, asset_id
                            )));
                        }
                        self.registry
                            .register_with_type(&registry_path, output.type_name.clone())?;
                        registry_path.clone()
                    }
                    Some(fragment) => {
                        let key = source_key.with_subasset(fragment).map_err(|error| {
                            AssetRegistryError::InvalidAssetKey(error.to_string())
                        })?;
                        let default_path = format!("{registry_path}#{fragment}");
                        let subasset_path = self
                            .registry
                            .lookup_by_key(&key)
                            .map(|entry| entry.path.clone())
                            .unwrap_or(default_path);
                        self.registry.register_with_id_key_and_type(
                            output.asset_id,
                            &subasset_path,
                            key,
                            output.type_name.clone(),
                        )?;
                        subasset_path
                    }
                };

                let staged_path = PathBuf::from(&output.output_path);
                if !staged_path.is_file() {
                    return Err(AssetRegistryError::Import(format!(
                        "importer output for {output_registry_path} did not write {}",
                        staged_path.display()
                    )));
                }
                let actual_hash = hash_file(&staged_path)?;
                if actual_hash != output.output_hash {
                    return Err(AssetRegistryError::Import(format!(
                        "importer output hash mismatch for {}: declared {}, actual {}",
                        staged_path.display(),
                        output.output_hash,
                        actual_hash
                    )));
                }
                let final_path = cache_transaction.final_path(&staged_path)?;
                if !final_output_paths.insert(final_path.clone()) {
                    return Err(AssetRegistryError::Import(format!(
                        "importer produced duplicate cache output {}",
                        final_path.display()
                    )));
                }
                staged_outputs.push((staged_path, final_path.clone()));
                outputs.push(ManifestOutput {
                    asset_id: output.asset_id,
                    subasset: output.subasset,
                    type_name: output.type_name,
                    output_path: final_path.to_string_lossy().to_string(),
                    output_hash: actual_hash,
                    dependencies: output.dependencies,
                });
            }

            if primary_count != 1 {
                return Err(AssetRegistryError::Import(format!(
                    "importer must produce exactly one primary output for {}; produced {}",
                    path.display(),
                    primary_count
                )));
            }

            for stale_id in prior_subasset_ids.difference(&emitted_ids) {
                let _ = self.registry.remove(*stale_id);
            }

            let dependency_snapshots = self.dependency_snapshots_for(&outputs);
            let record = ImportRecord {
                source_path: registry_path.clone(),
                profile_name: self.target.cache_key(),
                importer_id: metadata.id.to_string(),
                algorithm_version: metadata.algorithm_version.to_string(),
                input_fingerprint: final_fingerprint.value,
                fingerprint_inputs: final_fingerprint.inputs,
                dependency_snapshots,
                outputs,
            };
            let mut next_manifest = self.manifest.clone();
            next_manifest.upsert(record)?;
            let stored_record = next_manifest
                .get_for_profile(&registry_path, &self.target.cache_key())
                .expect("the candidate import record was inserted")
                .clone();
            let artifacts = compare_artifacts(previous_record.as_ref(), &stored_record.outputs);
            let next_output_paths: HashSet<PathBuf> = stored_record
                .outputs
                .iter()
                .map(|output| PathBuf::from(&output.output_path))
                .collect();
            let stale_output_paths: Vec<PathBuf> = previous_record
                .as_ref()
                .into_iter()
                .flat_map(|previous| previous.outputs.iter())
                .map(|output| PathBuf::from(&output.output_path))
                .filter(|output_path| !next_output_paths.contains(output_path))
                .collect();

            cache_transaction.commit(&staged_outputs, &stale_output_paths)?;
            self.manifest = next_manifest;

            Ok(ImportOutcome {
                asset_id,
                importer_id,
                source_path: relative_path,
                executed: true,
                artifacts,
            })
        })();

        if result.is_err() {
            self.registry = before_registry;
            self.manifest = before_manifest;
        }

        result
    }

    pub(super) fn primary_output_matches(&self, record: &ImportRecord, asset_id: AssetId) -> bool {
        let mut primary_outputs = record
            .outputs
            .iter()
            .filter(|output| output.subasset.is_none());
        let primary = primary_outputs.next();
        primary_outputs.next().is_none()
            && primary.is_some_and(|output| output.asset_id == asset_id)
    }

    pub(super) fn dependency_snapshots_match(&self, record: &ImportRecord) -> bool {
        record.dependency_snapshots.iter().all(|snapshot| {
            self.manifest
                .output_for_profile(snapshot.asset_id, &self.target.cache_key())
                .map(|output| output.output_hash.as_str())
                == snapshot.output_hash.as_deref()
        })
    }

    pub(super) fn recorded_outputs_are_valid(
        &self,
        record: &ImportRecord,
    ) -> Result<bool, AssetRegistryError> {
        Ok(record.profile_name == self.target.cache_key()
            && import_record_outputs_are_valid(&self.cache_dir, record)?)
    }

    fn dependency_snapshots_for(&self, outputs: &[ManifestOutput]) -> Vec<DependencySnapshot> {
        let current_hashes: HashMap<AssetId, &str> = outputs
            .iter()
            .map(|output| (output.asset_id, output.output_hash.as_str()))
            .collect();
        let mut dependency_ids: Vec<AssetId> = outputs
            .iter()
            .flat_map(|output| output.dependencies.iter().copied())
            .collect();
        dependency_ids.sort_by_key(ToString::to_string);
        dependency_ids.dedup();
        dependency_ids
            .into_iter()
            .map(|asset_id| DependencySnapshot {
                asset_id,
                output_hash: current_hashes
                    .get(&asset_id)
                    .map(|hash| (*hash).to_string())
                    .or_else(|| {
                        self.manifest
                            .output_for_profile(asset_id, &self.target.cache_key())
                            .map(|output| output.output_hash.clone())
                    }),
            })
            .collect()
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum PropagationVisit {
    Visiting,
    Complete,
}

fn ordered_propagation_sources(
    manifest: &ImportManifest,
    changed_assets: &HashSet<AssetId>,
    profile_name: &str,
) -> Vec<String> {
    let mut pending_assets: Vec<AssetId> = changed_assets.iter().copied().collect();
    pending_assets.sort_by_key(ToString::to_string);
    let mut visited_assets = HashSet::new();
    let mut affected_sources = HashSet::new();
    while let Some(asset_id) = pending_assets.pop() {
        if !visited_assets.insert(asset_id) {
            continue;
        }
        for source in manifest.dependent_sources_of(asset_id, profile_name) {
            if !affected_sources.insert(source.clone()) {
                continue;
            }
            if let Some(record) = manifest.get_for_profile(&source, profile_name) {
                pending_assets.extend(record.outputs.iter().map(|output| output.asset_id));
            }
        }
    }

    let mut sources: Vec<String> = affected_sources.iter().cloned().collect();
    sources.sort();
    let mut visits = HashMap::new();
    let mut ordered = Vec::with_capacity(sources.len());
    for source in sources {
        visit_propagation_source(
            &source,
            &affected_sources,
            manifest,
            profile_name,
            &mut visits,
            &mut ordered,
        );
    }
    ordered
}

fn visit_propagation_source(
    source: &str,
    affected_sources: &HashSet<String>,
    manifest: &ImportManifest,
    profile_name: &str,
    visits: &mut HashMap<String, PropagationVisit>,
    ordered: &mut Vec<String>,
) {
    match visits.get(source) {
        Some(PropagationVisit::Visiting | PropagationVisit::Complete) => return,
        None => {}
    }
    visits.insert(source.to_string(), PropagationVisit::Visiting);

    let mut upstream_sources = manifest
        .get_for_profile(source, profile_name)
        .into_iter()
        .flat_map(|record| record.outputs.iter())
        .flat_map(|output| output.dependencies.iter())
        .filter_map(|dependency| manifest.record_for_output(*dependency, profile_name))
        .map(|record| record.source_path.clone())
        .filter(|upstream| upstream != source && affected_sources.contains(upstream))
        .collect::<Vec<_>>();
    upstream_sources.sort();
    upstream_sources.dedup();
    for upstream in upstream_sources {
        visit_propagation_source(
            &upstream,
            affected_sources,
            manifest,
            profile_name,
            visits,
            ordered,
        );
    }

    visits.insert(source.to_string(), PropagationVisit::Complete);
    ordered.push(source.to_string());
}

fn compare_artifacts(
    previous: Option<&ImportRecord>,
    current: &[ManifestOutput],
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
                Some(previous) if *previous == output => ArtifactChangeKind::Unchanged,
                Some(_) => ArtifactChangeKind::Updated,
            };
            artifact_change(kind, output)
        })
        .collect();
    changes.extend(
        previous
            .into_iter()
            .flat_map(|record| record.outputs.iter())
            .filter(|output| !current_ids.contains(&output.asset_id))
            .map(|output| artifact_change(ArtifactChangeKind::Removed, output)),
    );
    changes.sort_by(|a, b| {
        a.asset_id
            .to_string()
            .cmp(&b.asset_id.to_string())
            .then_with(|| a.kind.cmp(&b.kind))
    });
    changes
}

fn artifact_change(kind: ArtifactChangeKind, output: &ManifestOutput) -> ArtifactChange {
    ArtifactChange {
        kind,
        asset_id: output.asset_id,
        subasset: output.subasset.clone(),
        type_name: output.type_name.clone(),
        output_path: PathBuf::from(&output.output_path),
        output_hash: output.output_hash.clone(),
        dependencies: output.dependencies.clone(),
    }
}

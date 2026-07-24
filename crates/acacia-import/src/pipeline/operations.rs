use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetKey, AssetRegistryError, DependencySnapshot, ImportExecuteRequest, ImportManifest,
    ImportRecord, ImportResult, ImportValidateSettingsRequest, ManifestOutput,
};
use acacia_core::AssetId;

use super::fingerprint::{compose_importer_fingerprint_salt, compute_fingerprint};
use super::paths::source_path_from_registry_path;
use super::{ArtifactChange, ArtifactChangeKind, ImportOptions, ImportOutcome, ImportPipeline};

impl ImportPipeline {
    pub fn import_all(&mut self) -> Result<Vec<ImportOutcome>, AssetRegistryError> {
        self.ensure_write()?;
        let importable_files = self.discover_importable_files()?;

        for file_path in &importable_files {
            let registry_path = self.registry_asset_path(file_path)?;
            self.register_imported_source(file_path, &registry_path)?;
        }

        let mut outcomes = Vec::new();
        let mut changed_assets = HashSet::new();
        for file_path in importable_files {
            let outcome = self.import_file(&file_path)?;
            changed_assets.extend(outcome.changed_asset_ids());
            outcomes.push(outcome);
        }

        let propagation_sources = ordered_propagation_sources(&self.manifest, &changed_assets);
        for source in propagation_sources {
            let triggered = self.manifest.get(&source).is_some_and(|record| {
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
        self.import_file_with_options(path, ImportOptions { force: true })
    }

    pub fn import_file_with_options(
        &mut self,
        path: &Path,
        options: ImportOptions,
    ) -> Result<ImportOutcome, AssetRegistryError> {
        self.ensure_write()?;
        let relative_path = self.relative_asset_path(path)?;
        let registry_path = self.registry_asset_path(path)?;
        let before_registry = self.registry.clone();
        let before_manifest = self.manifest.clone();
        let setup = (|| {
            let binding = self.register_imported_source(path, &registry_path)?;
            let asset_id = self
                .registry
                .lookup_by_path(&registry_path)
                .expect("the imported source was registered before analysis")
                .id();
            let importer_id = binding.importer_id().to_owned();
            let settings = binding.settings().clone();
            let metadata = self
                .importer_registry
                .catalog_entry_by_id(&importer_id)
                .map_err(|error| AssetRegistryError::Import(error.to_string()))?
                .metadata()
                .clone();
            let importer = self.importer_by_id(&importer_id)?;
            importer
                .validate_settings(&ImportValidateSettingsRequest {
                    settings: settings.clone(),
                })
                .map_err(|error| {
                    AssetRegistryError::Import(format!(
                        "importer '{}' rejected persisted settings: {error}",
                        metadata.id
                    ))
                })?;
            let request = self.analyze_request(asset_id, &registry_path, path, settings.clone())?;
            let analysis = importer.analyze(&request)?;
            analysis.validate_for(&request)?;
            let identity_salt =
                compose_importer_fingerprint_salt(&metadata, &settings, analysis.identity_salt());
            let preflight = compute_fingerprint(
                path,
                analysis.fingerprint_inputs(),
                &identity_salt,
                &self.target,
            )?;
            let previous_record = self.manifest.get(&registry_path).cloned();
            let previous_outputs_valid = match previous_record.as_ref() {
                Some(record) => self.recorded_outputs_are_valid(record)?,
                None => false,
            };
            Ok::<_, AssetRegistryError>((
                asset_id,
                importer_id,
                metadata,
                settings,
                analysis,
                preflight,
                previous_record,
                previous_outputs_valid,
            ))
        })();
        let (
            asset_id,
            importer_id,
            metadata,
            settings,
            analysis,
            preflight,
            previous_record,
            previous_outputs_valid,
        ) = match setup {
            Ok(setup) => setup,
            Err(error) => {
                self.registry = before_registry;
                self.manifest = before_manifest;
                return Err(error);
            }
        };
        if !options.force
            && !self.manifest.needs_reimport(
                &registry_path,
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
            let mut artifacts = record
                .outputs
                .iter()
                .map(|output| artifact_change(ArtifactChangeKind::Unchanged, output))
                .collect::<Vec<_>>();
            self.resolve_artifact_paths(&mut artifacts)?;
            return Ok(ImportOutcome {
                asset_id,
                importer_id,
                source_path: relative_path,
                executed: false,
                artifacts,
            });
        }

        let result = (|| {
            let savepoint = self
                .write
                .as_ref()
                .expect("ensure_write installed a project import transaction")
                .begin_savepoint(&self.target)?;
            let savepoint_output_dir = savepoint.output_dir().to_str().ok_or_else(|| {
                AssetRegistryError::Import(format!(
                    "import savepoint path {} is not UTF-8",
                    savepoint.output_dir().display()
                ))
            })?;

            let analyze_request = self.analyze_request(asset_id, &registry_path, path, settings)?;
            let ctx = ImportExecuteRequest::from_analysis(
                &analyze_request,
                &analysis,
                savepoint_output_dir,
            )?;

            let import_result: ImportResult = self.importer_by_id(&importer_id)?.execute(&ctx)?;
            ctx.validate_result(&import_result)?;
            if import_result.outputs.is_empty() {
                return Err(AssetRegistryError::Import(format!(
                    "importer produced no outputs for {}",
                    path.display()
                )));
            }

            let source_key = AssetKey::project(&registry_path)
                .map_err(|error| AssetRegistryError::InvalidAssetKey(error.to_string()))?;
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

                match &output.subasset {
                    None => {
                        primary_count += 1;
                        if output.asset_id != asset_id {
                            return Err(AssetRegistryError::Import(format!(
                                "primary output id {} does not match source id {}",
                                output.asset_id, asset_id
                            )));
                        }
                        self.registry
                            .set_output_type(asset_id, output.type_name.clone())?;
                    }
                    Some(fragment) => {
                        let expected_id = AssetId::subasset(asset_id, fragment);
                        if output.asset_id != expected_id {
                            return Err(AssetRegistryError::Import(format!(
                                "generated subasset '{fragment}' declared id {}, expected {}",
                                output.asset_id, expected_id
                            )));
                        }
                        self.registry.register_generated_subasset(
                            asset_id,
                            fragment,
                            output.type_name.clone(),
                        )?;
                    }
                }

                let staged_path = PathBuf::from(&output.output_path);
                staged_outputs.push(staged_path);
                outputs.push(ManifestOutput {
                    asset_id: output.asset_id,
                    subasset: output.subasset,
                    type_name: output.type_name,
                    output_path: String::new(),
                    output_hash: String::new(),
                    dependencies: output.dependencies,
                });
            }
            let prepared = savepoint.prepare(&staged_outputs)?;
            for (output, prepared_output) in outputs.iter_mut().zip(prepared.outputs()) {
                output.output_path = prepared_output.store_path().to_owned();
                output.output_hash = prepared_output.sha256().to_owned();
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
                importer_id: metadata.id.to_string(),
                algorithm_version: metadata.algorithm_version.to_string(),
                input_fingerprint: preflight.value,
                fingerprint_inputs: preflight.inputs,
                dependency_snapshots,
                outputs,
            };
            let mut next_manifest = self.manifest.clone();
            next_manifest.upsert(record)?;
            let stored_record = next_manifest
                .get(&registry_path)
                .expect("the candidate import record was inserted")
                .clone();
            let mut artifacts = compare_artifacts(previous_record.as_ref(), &stored_record.outputs);
            self.resolve_artifact_paths(&mut artifacts)?;
            self.write
                .as_ref()
                .expect("ensure_write installed a project import transaction")
                .publish_savepoint(prepared)?;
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
                .output(snapshot.asset_id)
                .map(|output| output.output_hash.as_str())
                == snapshot.output_hash.as_deref()
        })
    }

    pub(super) fn recorded_outputs_are_valid(
        &self,
        record: &ImportRecord,
    ) -> Result<bool, AssetRegistryError> {
        self.write
            .as_ref()
            .expect("import state is loaded before output validation")
            .record_outputs_are_valid(&self.target, record)
    }

    fn resolve_artifact_paths(
        &self,
        artifacts: &mut [ArtifactChange],
    ) -> Result<(), AssetRegistryError> {
        let write = self
            .write
            .as_ref()
            .expect("import state is loaded before artifact resolution");
        for artifact in artifacts {
            let stored_path = artifact.output_path.to_str().ok_or_else(|| {
                AssetRegistryError::Import(format!(
                    "artifact path {} is not UTF-8",
                    artifact.output_path.display()
                ))
            })?;
            artifact.output_path = write.output_path(stored_path)?;
        }
        Ok(())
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
                            .output(asset_id)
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
) -> Vec<String> {
    let mut pending_assets: Vec<AssetId> = changed_assets.iter().copied().collect();
    pending_assets.sort_by_key(ToString::to_string);
    let mut visited_assets = HashSet::new();
    let mut affected_sources = HashSet::new();
    while let Some(asset_id) = pending_assets.pop() {
        if !visited_assets.insert(asset_id) {
            continue;
        }
        for source in manifest.dependent_sources_of(asset_id) {
            if !affected_sources.insert(source.clone()) {
                continue;
            }
            if let Some(record) = manifest.get(&source) {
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
    visits: &mut HashMap<String, PropagationVisit>,
    ordered: &mut Vec<String>,
) {
    match visits.get(source) {
        Some(PropagationVisit::Visiting | PropagationVisit::Complete) => return,
        None => {}
    }
    visits.insert(source.to_string(), PropagationVisit::Visiting);

    let mut upstream_sources = manifest
        .get(source)
        .into_iter()
        .flat_map(|record| record.outputs.iter())
        .flat_map(|output| output.dependencies.iter())
        .filter_map(|dependency| manifest.record_for_output(*dependency))
        .map(|record| record.source_path.clone())
        .filter(|upstream| upstream != source && affected_sources.contains(upstream))
        .collect::<Vec<_>>();
    upstream_sources.sort();
    upstream_sources.dedup();
    for upstream in upstream_sources {
        visit_propagation_source(&upstream, affected_sources, manifest, visits, ordered);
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
                Some(previous) if artifact_contents_equal(previous, output) => {
                    ArtifactChangeKind::Unchanged
                }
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

fn artifact_contents_equal(previous: &ManifestOutput, current: &ManifestOutput) -> bool {
    previous.asset_id == current.asset_id
        && previous.subasset == current.subasset
        && previous.type_name == current.type_name
        && previous.output_hash == current.output_hash
        && previous.dependencies == current.dependencies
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

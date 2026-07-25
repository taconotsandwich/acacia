use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetKey, AssetRegistryError, ImportExecuteRequest, ImportManifest, ImportRecord, ImportResult,
    ManifestOutput, ProjectImportWrite,
};
use acacia_core::AssetId;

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
            let Some(relative_path) = source_path_from_registry_path(source.path_without_scheme())
            else {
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
        let canonical_path = self.canonical_import_source(path)?;
        let path = canonical_path.as_path();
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
            let request = self.analyze_request(asset_id, &registry_path, path, settings)?;
            let action = self.importer_registry.materialize_action(
                &importer_id,
                &request,
                &self.manifest,
            )?;
            let previous_record = self.manifest.get(action.primary().source_key()).cloned();
            let previous_outputs_valid = match previous_record.as_ref() {
                Some(record) => self.recorded_outputs_are_valid(record)?,
                None => false,
            };
            Ok::<_, AssetRegistryError>((
                asset_id,
                importer_id,
                request,
                action,
                previous_record,
                previous_outputs_valid,
            ))
        })();
        let (
            asset_id,
            importer_id,
            analyze_request,
            mut action,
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
        let skip_candidate = !options.force
            && previous_record.as_ref().is_some_and(|record| {
                record.action == action && self.primary_output_matches(record, asset_id)
            })
            && previous_outputs_valid;
        if skip_candidate {
            let revalidated = match self.importer_registry.materialize_action(
                &importer_id,
                &analyze_request,
                &self.manifest,
            ) {
                Ok(action) => action,
                Err(error) => {
                    self.registry = before_registry;
                    self.manifest = before_manifest;
                    return Err(error);
                }
            };
            if revalidated == action {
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
                return Ok(ImportOutcome {
                    asset_id,
                    importer_id,
                    source_path: relative_path,
                    executed: false,
                    artifacts,
                });
            }
            action = revalidated;
        }

        let result = (|| {
            let savepoint = self
                .write
                .as_ref()
                .expect("ensure_write installed a project import transaction")
                .begin_savepoint()?;
            let savepoint_output_dir = savepoint.output_dir().to_str().ok_or_else(|| {
                AssetRegistryError::Import(format!(
                    "import savepoint path {} is not UTF-8",
                    savepoint.output_dir().display()
                ))
            })?;

            let ctx = ImportExecuteRequest::new(
                action.clone(),
                analyze_request.source_path(),
                savepoint_output_dir,
                analyze_request.asset_root(),
            )?;

            let import_result: ImportResult = self.importer_by_id(&importer_id)?.execute(&ctx)?;
            ctx.validate_result(&import_result)?;
            if import_result.outputs.is_empty() {
                return Err(AssetRegistryError::Import(format!(
                    "importer produced no outputs for {}",
                    path.display()
                )));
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
                pending_outputs.push(output);
            }
            let prepared = savepoint.prepare(&staged_outputs)?;
            let verified_action = self.importer_registry.materialize_action(
                &importer_id,
                &analyze_request,
                &self.manifest,
            )?;
            if verified_action != action {
                return Err(AssetRegistryError::Import(format!(
                    "import inputs changed while importer `{importer_id}` executed for {}",
                    path.display()
                )));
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
                return Err(AssetRegistryError::Import(format!(
                    "importer must produce exactly one primary output for {}; produced {}",
                    path.display(),
                    primary_count
                )));
            }

            for stale_id in prior_subasset_ids.difference(&emitted_ids) {
                let _ = self.registry.remove(*stale_id);
            }

            let record = ImportRecord { action, outputs };
            let mut next_manifest = self.manifest.clone();
            next_manifest.upsert(record)?;
            let stored_record = next_manifest
                .get(&source_key)
                .expect("the candidate import record was inserted")
                .clone();
            let write = self
                .write
                .as_ref()
                .expect("ensure_write installed a project import transaction");
            let artifacts =
                compare_artifacts(previous_record.as_ref(), &stored_record.outputs, write);
            write.publish_savepoint(prepared)?;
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

#[derive(Clone, Copy, Eq, PartialEq)]
enum PropagationVisit {
    Visiting,
    Complete,
}

fn ordered_propagation_sources(
    manifest: &ImportManifest,
    changed_assets: &HashSet<AssetId>,
) -> Vec<AssetKey> {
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

    let mut sources: Vec<AssetKey> = affected_sources.iter().cloned().collect();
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
    source: &AssetKey,
    affected_sources: &HashSet<AssetKey>,
    manifest: &ImportManifest,
    visits: &mut HashMap<AssetKey, PropagationVisit>,
    ordered: &mut Vec<AssetKey>,
) {
    match visits.get(source) {
        Some(PropagationVisit::Visiting | PropagationVisit::Complete) => return,
        None => {}
    }
    visits.insert(source.clone(), PropagationVisit::Visiting);

    let mut upstream_sources = manifest
        .get(source)
        .into_iter()
        .flat_map(|record| record.outputs.iter())
        .flat_map(|output| output.dependencies.iter())
        .filter_map(|dependency| manifest.record_for_output(*dependency))
        .map(|record| record.action.primary().source_key().clone())
        .filter(|upstream| upstream != source && affected_sources.contains(upstream))
        .collect::<Vec<_>>();
    upstream_sources.sort();
    upstream_sources.dedup();
    for upstream in upstream_sources {
        visit_propagation_source(&upstream, affected_sources, manifest, visits, ordered);
    }

    visits.insert(source.clone(), PropagationVisit::Complete);
    ordered.push(source.clone());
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

fn artifact_change(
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

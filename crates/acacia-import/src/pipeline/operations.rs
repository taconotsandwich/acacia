use std::collections::{HashMap, HashSet};
use std::path::Path;

use acacia_asset::{AssetKey, AssetRegistryError, ImportManifest, ImportRecord};
use acacia_core::AssetId;
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use super::execution::{artifact_change, ImportExecution};
use super::failure::{project_failure, source_failure};
use super::paths::source_path_from_registry_path;
use super::{ArtifactChangeKind, ImportOptions, ImportOutcome, ImportPipeline};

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
        let importable_files = self.discover_importable_files()?;

        for file_path in &importable_files {
            let registry_path = self.registry_asset_path(file_path).map_err(|error| {
                source_failure(
                    file_path,
                    &self.target,
                    None,
                    None,
                    None,
                    ImportFailurePhase::Preparation,
                    ImportFailureKind::InvalidInput,
                    error,
                )
            })?;
            let source_key = AssetKey::project(&registry_path).map_err(|error| {
                source_failure(
                    file_path,
                    &self.target,
                    None,
                    None,
                    None,
                    ImportFailurePhase::Preparation,
                    ImportFailureKind::InvalidInput,
                    AssetRegistryError::InvalidAssetKey(error.to_string()),
                )
            })?;
            self.register_imported_source(file_path, &registry_path)
                .map_err(|error| {
                    source_failure(
                        file_path,
                        &self.target,
                        Some(&source_key),
                        None,
                        None,
                        ImportFailurePhase::Preparation,
                        ImportFailureKind::InvalidInput,
                        error,
                    )
                })?;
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
        let canonical_path = self.canonical_import_source(path).map_err(|error| {
            let kind = match &error {
                AssetRegistryError::Io(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    ImportFailureKind::SourceNotFound
                }
                AssetRegistryError::Io(_) => ImportFailureKind::Io,
                _ => ImportFailureKind::InvalidInput,
            };
            source_failure(
                path,
                &self.target,
                None,
                None,
                None,
                ImportFailurePhase::Preparation,
                kind,
                error,
            )
        })?;
        let path = canonical_path.as_path();
        let relative_path = self.relative_asset_path(path).map_err(|error| {
            source_failure(
                path,
                &self.target,
                None,
                None,
                None,
                ImportFailurePhase::Preparation,
                ImportFailureKind::InvalidInput,
                error,
            )
        })?;
        let registry_path = self.registry_asset_path(path).map_err(|error| {
            source_failure(
                path,
                &self.target,
                None,
                None,
                None,
                ImportFailurePhase::Preparation,
                ImportFailureKind::InvalidInput,
                error,
            )
        })?;
        let source_key = AssetKey::project(&registry_path).map_err(|error| {
            source_failure(
                path,
                &self.target,
                None,
                None,
                None,
                ImportFailurePhase::Preparation,
                ImportFailureKind::InvalidInput,
                AssetRegistryError::InvalidAssetKey(error.to_string()),
            )
        })?;
        let before_registry = self.registry.clone();
        let before_manifest = self.manifest.clone();
        let setup = (|| {
            let binding = self
                .register_imported_source(path, &registry_path)
                .map_err(|error| {
                    source_failure(
                        path,
                        &self.target,
                        Some(&source_key),
                        None,
                        None,
                        ImportFailurePhase::Preparation,
                        ImportFailureKind::InvalidInput,
                        error,
                    )
                })?;
            let asset_id = self
                .registry
                .lookup_by_path(&registry_path)
                .expect("the imported source was registered before analysis")
                .id();
            let importer_id = binding.importer_id().to_owned();
            let settings = binding.settings().clone();
            let request = self
                .analyze_request(asset_id, &registry_path, path, settings)
                .map_err(|error| {
                    source_failure(
                        path,
                        &self.target,
                        Some(&source_key),
                        Some(asset_id),
                        Some(&importer_id),
                        ImportFailurePhase::Analysis,
                        ImportFailureKind::InvalidAction,
                        error,
                    )
                })?;
            let evaluation = self.importer_registry.evaluate_action(
                &importer_id,
                &request,
                &self.manifest,
                |record| self.recorded_outputs_are_valid(record),
            )?;
            let previous_record = self
                .manifest
                .get(evaluation.action().primary().source_key())
                .cloned();
            Ok::<_, ImportFailure>((asset_id, importer_id, request, evaluation, previous_record))
        })();
        let (asset_id, importer_id, analyze_request, evaluation, previous_record) = match setup {
            Ok(setup) => setup,
            Err(error) => {
                self.registry = before_registry;
                self.manifest = before_manifest;
                return Err(error);
            }
        };
        let mut action = evaluation.action().clone();
        let skip_candidate = !options.force && evaluation.is_current();
        if skip_candidate {
            let revalidated = match self.importer_registry.evaluate_action(
                &importer_id,
                &analyze_request,
                &self.manifest,
                |record| self.recorded_outputs_are_valid(record),
            ) {
                Ok(evaluation) => evaluation,
                Err(error) => {
                    self.registry = before_registry;
                    self.manifest = before_manifest;
                    return Err(error);
                }
            };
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
                return Ok(ImportOutcome {
                    asset_id,
                    importer_id,
                    source_path: relative_path,
                    executed: false,
                    artifacts,
                });
            }
            action = revalidated.into_action();
        }

        let result = self.execute_import_action(
            path,
            ImportExecution {
                asset_id,
                importer_id,
                relative_path,
                analyze_request,
                action,
                previous_record,
            },
            &before_registry,
        );

        if result.is_err() {
            self.registry = before_registry;
            self.manifest = before_manifest;
        }

        result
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

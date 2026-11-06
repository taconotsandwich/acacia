use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetKey, AssetRegistryError, ImportActionIdentity, ImportAnalysis, ImportAnalyzeRequest,
};
use acacia_core::{AssetId, DependencyGraph};
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use super::failure::{FailingSource, action_failure, project_failure, source_failure};
use super::selection::expanded_source_paths;
use super::{
    ImportBatchAction, ImportBatchProgress, ImportBatchProgressReporter, ImportPipeline,
    PublishedImportGraph,
};

mod batch_graph;
mod claims;

use batch_graph::build_batch_plan;
use claims::retained_claim_roots;

pub(super) struct PlannedImport {
    pub(super) path: PathBuf,
    pub(super) asset_id: AssetId,
    pub(super) importer_id: String,
    pub(super) relative_path: String,
    pub(super) analyze_request: ImportAnalyzeRequest,
    pub(super) analysis: ImportAnalysis,
    pub(super) planning_action: ImportActionIdentity,
    pub(super) internal_dependencies: Vec<AssetId>,
}

impl PlannedImport {
    pub(super) fn source_key(&self) -> &AssetKey {
        self.analyze_request.source_key()
    }

    pub(super) fn progress_action(&self, index: usize) -> ImportBatchAction {
        ImportBatchAction {
            index,
            asset_id: self.asset_id,
            importer_id: self.importer_id.clone(),
            source_path: self.source_key().path_without_scheme().to_string(),
        }
    }
}

pub(super) struct ImportBatchPlan {
    pub(super) actions: Vec<Option<PlannedImport>>,
    pub(super) graph: DependencyGraph,
    pub(super) registered_asset_ids: Vec<Vec<AssetId>>,
    pub(super) claimed_source_keys: Vec<Vec<AssetKey>>,
}

impl ImportBatchPlan {
    pub(super) fn into_schedule_parts(self) -> (Vec<Option<PlannedImport>>, DependencyGraph) {
        (self.actions, self.graph)
    }

    pub(super) fn progress_actions(&self) -> Vec<ImportBatchAction> {
        self.actions
            .iter()
            .enumerate()
            .filter_map(|(index, action)| {
                action.as_ref().map(|action| action.progress_action(index))
            })
            .collect()
    }

    pub(super) fn registered_asset_ids(&self) -> impl Iterator<Item = AssetId> + '_ {
        self.registered_asset_ids.iter().flatten().copied()
    }

    pub(super) fn claimed_source_keys(&self) -> impl Iterator<Item = &AssetKey> {
        self.claimed_source_keys.iter().flatten()
    }

    #[cfg(all(
        test,
        feature = "import-worker-fixtures",
        feature = "acacia-animation2d",
        feature = "acacia-animation3d"
    ))]
    pub(super) fn into_dependency_order(mut self) -> Vec<PlannedImport> {
        self.graph
            .topological_order()
            .expect("validated import batch graph must remain acyclic")
            .into_iter()
            .map(|index| {
                self.actions[index]
                    .take()
                    .expect("dependency order emits each planned import once")
            })
            .collect()
    }
}

struct Candidate {
    planned: PlannedImport,
}

struct RegisteredImport {
    path: PathBuf,
    relative_path: String,
    registry_path: String,
    source_key: AssetKey,
    asset_id: AssetId,
    importer_id: String,
    settings: acacia_asset::ImporterSettings,
}

impl ImportPipeline {
    pub(super) fn plan_import_batch(
        &mut self,
        reporter: &mut ImportBatchProgressReporter<'_>,
    ) -> Result<ImportBatchPlan, ImportFailure> {
        let before_registry = self.registry.clone();
        let before_manifest = self.manifest.clone();
        let result = self.plan_import_batch_transaction(reporter);
        if result.is_err() {
            self.registry = before_registry;
            self.manifest = before_manifest;
        }
        result
    }

    pub(super) fn plan_selected_import_batch(
        &mut self,
        selected: &BTreeSet<PathBuf>,
        reporter: &mut ImportBatchProgressReporter<'_>,
    ) -> Result<ImportBatchPlan, ImportFailure> {
        let before_registry = self.registry.clone();
        let before_manifest = self.manifest.clone();
        let result = self.plan_selected_import_batch_transaction(selected, reporter);
        if result.is_err() {
            self.registry = before_registry;
            self.manifest = before_manifest;
        }
        result
    }

    fn plan_import_batch_transaction(
        &mut self,
        reporter: &mut ImportBatchProgressReporter<'_>,
    ) -> Result<ImportBatchPlan, ImportFailure> {
        let files = self.discover_importable_files()?;
        self.prune_deleted_sources()?;
        let source_keys = files
            .iter()
            .map(|path| {
                let registry_path = self
                    .registry_asset_path(path)
                    .expect("discovered import sources are canonical asset paths");
                AssetKey::project(&registry_path)
                    .expect("discovered import sources form canonical project keys")
            })
            .collect::<BTreeSet<_>>();
        reporter.emit(ImportBatchProgress::PlanExpanded {
            source_paths: expanded_source_paths(&source_keys),
        });
        let candidates = self.analyze_import_files(&files)?;
        self.finish_import_candidates(candidates)
    }

    fn plan_selected_import_batch_transaction(
        &mut self,
        selected: &BTreeSet<PathBuf>,
        reporter: &mut ImportBatchProgressReporter<'_>,
    ) -> Result<ImportBatchPlan, ImportFailure> {
        let mut source_keys = self.authoritative_selected_source_keys(selected)?;
        self.retain_sources_with_invalid_outputs(&mut source_keys)?;
        reporter.emit(ImportBatchProgress::PlanExpanded {
            source_paths: expanded_source_paths(&source_keys),
        });
        loop {
            let files = source_keys
                .iter()
                .map(|source| self.project_root.join(source.path_without_scheme()))
                .collect::<Vec<_>>();
            let candidates = self.analyze_import_files(&files)?;
            let prerequisites = self.current_prerequisite_sources(&candidates);
            let additions = prerequisites
                .difference(&source_keys)
                .cloned()
                .collect::<Vec<_>>();
            if additions.is_empty() {
                return self.finish_import_candidates(candidates);
            }
            source_keys.extend(additions);
            reporter.emit(ImportBatchProgress::PlanExpanded {
                source_paths: expanded_source_paths(&source_keys),
            });
        }
    }

    fn analyze_import_files(&mut self, files: &[PathBuf]) -> Result<Vec<Candidate>, ImportFailure> {
        let registered = files
            .iter()
            .map(|path| self.register_import(path))
            .collect::<Result<Vec<_>, _>>()?;
        registered
            .into_iter()
            .map(|source| self.analyze_registered_import(source))
            .collect()
    }

    fn finish_import_candidates(
        &mut self,
        mut candidates: Vec<Candidate>,
    ) -> Result<ImportBatchPlan, ImportFailure> {
        candidates.sort_by(|left, right| left.planned.source_key().cmp(right.planned.source_key()));
        validate_unique_candidates(&candidates, &self.project_root, &self.target)?;

        let source_keys = candidates
            .iter()
            .map(|candidate| candidate.planned.source_key().clone())
            .collect::<Vec<_>>();
        let claims = candidates
            .iter()
            .map(|candidate| {
                candidate
                    .planned
                    .planning_action
                    .source_inputs()
                    .iter()
                    .filter(|input| input.is_claimed())
                    .map(|input| input.source_key().clone())
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let retained =
            retained_claim_roots(&source_keys, &claims, &self.project_root, &self.target)?;
        let mut claimed_owner_by_source = BTreeMap::new();
        for (index, retained) in retained.iter().copied().enumerate() {
            if !retained {
                continue;
            }
            for claimed in &claims[index] {
                let previous =
                    claimed_owner_by_source.insert(claimed.clone(), source_keys[index].clone());
                assert!(
                    previous.is_none(),
                    "validated retained claim roots assign one owner per claimed source"
                );
            }
        }
        let mut claimed_candidates = BTreeMap::new();
        let mut retained_candidates = Vec::new();
        for (index, candidate) in candidates.into_iter().enumerate() {
            if retained[index] {
                retained_candidates.push(candidate);
            } else {
                claimed_candidates.insert(
                    candidate.planned.source_key().clone(),
                    candidate.planned.asset_id,
                );
                self.manifest.remove_source(candidate.planned.source_key());
            }
        }

        build_batch_plan(
            retained_candidates,
            &claimed_candidates,
            &claimed_owner_by_source,
            &self.registry,
            &self.manifest,
            &self.project_root,
            &self.target,
        )
    }

    fn current_prerequisite_sources(&self, candidates: &[Candidate]) -> BTreeSet<AssetKey> {
        let published_graph = PublishedImportGraph::from_manifest(&self.manifest);
        let candidate_sources_by_id = candidates
            .iter()
            .map(|candidate| {
                (
                    candidate.planned.asset_id,
                    candidate.planned.source_key().clone(),
                )
            })
            .collect::<HashMap<_, _>>();
        let candidate_sources = candidate_sources_by_id
            .values()
            .cloned()
            .collect::<BTreeSet<_>>();
        let current_claim_owners = candidates
            .iter()
            .flat_map(|candidate| {
                candidate
                    .planned
                    .planning_action
                    .source_inputs()
                    .iter()
                    .filter(|input| input.is_claimed())
                    .map(|input| {
                        (
                            input.source_key().clone(),
                            candidate.planned.source_key().clone(),
                        )
                    })
            })
            .fold(
                BTreeMap::<AssetKey, BTreeSet<AssetKey>>::new(),
                |mut owners, (source, owner)| {
                    owners.entry(source).or_default().insert(owner);
                    owners
                },
            );
        let mut prerequisites = BTreeSet::new();
        for candidate in candidates {
            for dependency in candidate.planned.planning_action.asset_dependencies() {
                if let Some(source) = candidate_sources_by_id.get(&dependency.asset_id()) {
                    retain_prerequisite_source(
                        source.clone(),
                        &candidate_sources,
                        &current_claim_owners,
                        &published_graph,
                        &mut prerequisites,
                    );
                }
                if let Some(record) = self.manifest.record_for_output(dependency.asset_id()) {
                    retain_prerequisite_source(
                        record.action.primary().source_key().clone(),
                        &candidate_sources,
                        &current_claim_owners,
                        &published_graph,
                        &mut prerequisites,
                    );
                }
                if let Some(entry) = self.registry.lookup(dependency.asset_id()) {
                    if let Some(source) = project_source_key(entry.key().as_str()) {
                        if candidate_sources.contains(&source)
                            || self.manifest.get(&source).is_some()
                            || !published_graph
                                .claimed_owners_for_source(&source)
                                .is_empty()
                            || self
                                .registry
                                .lookup_by_key(&source)
                                .is_some_and(|entry| entry.importer().is_some())
                        {
                            retain_prerequisite_source(
                                source,
                                &candidate_sources,
                                &current_claim_owners,
                                &published_graph,
                                &mut prerequisites,
                            );
                        }
                    }
                }
                for reference in dependency.references() {
                    let Some(source) = project_source_key(reference) else {
                        continue;
                    };
                    if candidate_sources.contains(&source)
                        || self.manifest.get(&source).is_some()
                        || !published_graph
                            .claimed_owners_for_source(&source)
                            .is_empty()
                        || self
                            .registry
                            .lookup_by_key(&source)
                            .is_some_and(|entry| entry.importer().is_some())
                    {
                        retain_prerequisite_source(
                            source,
                            &candidate_sources,
                            &current_claim_owners,
                            &published_graph,
                            &mut prerequisites,
                        );
                    }
                }
            }
        }
        prerequisites
    }

    fn register_import(&mut self, path: &Path) -> Result<RegisteredImport, ImportFailure> {
        let canonical_path = self.canonical_import_source(path).map_err(|error| {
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
        })?;
        let path = canonical_path.as_path();
        let relative_path = self.relative_asset_path(path).map_err(|error| {
            source_failure(
                FailingSource::at(path),
                &self.target,
                ImportFailurePhase::Preparation,
                ImportFailureKind::InvalidInput,
                error,
            )
        })?;
        let registry_path = self.registry_asset_path(path).map_err(|error| {
            source_failure(
                FailingSource::at(path),
                &self.target,
                ImportFailurePhase::Preparation,
                ImportFailureKind::InvalidInput,
                error,
            )
        })?;
        let source_key = AssetKey::project(&registry_path).map_err(|error| {
            source_failure(
                FailingSource::at(path),
                &self.target,
                ImportFailurePhase::Preparation,
                ImportFailureKind::InvalidInput,
                AssetRegistryError::InvalidAssetKey(error.to_string()),
            )
        })?;
        let binding = self
            .register_imported_source(path, &registry_path)
            .map_err(|error| {
                source_failure(
                    FailingSource {
                        key: Some(&source_key),
                        ..FailingSource::at(path)
                    },
                    &self.target,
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
        Ok(RegisteredImport {
            path: canonical_path,
            relative_path,
            registry_path,
            source_key,
            asset_id,
            importer_id,
            settings: binding.settings().clone(),
        })
    }

    fn analyze_registered_import(
        &self,
        registered: RegisteredImport,
    ) -> Result<Candidate, ImportFailure> {
        let RegisteredImport {
            path,
            relative_path,
            registry_path,
            source_key,
            asset_id,
            importer_id,
            settings,
        } = registered;
        let request = self
            .analyze_request(asset_id, &registry_path, &path, settings)
            .map_err(|error| {
                source_failure(
                    FailingSource {
                        key: Some(&source_key),
                        asset_id: Some(asset_id),
                        importer_id: Some(&importer_id),
                        ..FailingSource::at(&path)
                    },
                    &self.target,
                    ImportFailurePhase::Analysis,
                    ImportFailureKind::InvalidAction,
                    error,
                )
            })?;
        let analysis = self
            .importer_registry
            .analyze_action(&importer_id, &request)?;
        let planning_action = self.importer_registry.materialize_analyzed_action(
            &importer_id,
            &request,
            &analysis,
            &self.manifest,
        )?;
        validate_no_same_source_dependencies(
            &path,
            &planning_action,
            &self.registry,
            &self.manifest,
        )?;

        Ok(Candidate {
            planned: PlannedImport {
                path,
                asset_id,
                importer_id,
                relative_path,
                analyze_request: request,
                analysis,
                planning_action,
                internal_dependencies: Vec::new(),
            },
        })
    }
}

fn retain_prerequisite_source(
    source: AssetKey,
    candidate_sources: &BTreeSet<AssetKey>,
    current_claim_owners: &BTreeMap<AssetKey, BTreeSet<AssetKey>>,
    published_graph: &PublishedImportGraph,
    prerequisites: &mut BTreeSet<AssetKey>,
) {
    let published_owners = published_graph.claimed_owners_for_source(&source);
    if published_owners
        .iter()
        .any(|owner| !candidate_sources.contains(owner))
    {
        prerequisites.extend(published_owners);
        return;
    }
    if let Some(current_owners) = current_claim_owners.get(&source) {
        prerequisites.extend(current_owners.iter().cloned());
        return;
    }
    prerequisites.insert(source);
}

fn validate_no_same_source_dependencies(
    path: &Path,
    action: &ImportActionIdentity,
    registry: &acacia_asset::AssetRegistry,
    manifest: &acacia_asset::ImportManifest,
) -> Result<(), ImportFailure> {
    let source = action.primary().source_key();
    for dependency in action.asset_dependencies() {
        let reference_matches = dependency
            .references()
            .iter()
            .filter_map(|reference| project_source_key(reference))
            .any(|owner| &owner == source);
        let registry_matches = registry
            .lookup(dependency.asset_id())
            .and_then(|entry| project_source_key(entry.key().as_str()))
            .is_some_and(|owner| &owner == source);
        let manifest_matches = manifest
            .record_for_output(dependency.asset_id())
            .is_some_and(|record| record.action.primary().source_key() == source);
        if reference_matches || registry_matches || manifest_matches {
            return Err(action_failure(
                path,
                action.target(),
                action,
                ImportFailurePhase::Evaluation,
                ImportFailureKind::InvalidAction,
                AssetRegistryError::Import(format!(
                    "import source `{source}` depends on its own output {}",
                    dependency.asset_id()
                )),
            ));
        }
    }
    Ok(())
}

fn validate_unique_candidates(
    candidates: &[Candidate],
    project_root: &Path,
    target: &acacia_asset::ImportTarget,
) -> Result<(), ImportFailure> {
    let mut ids = HashMap::<AssetId, &AssetKey>::new();
    let mut previous_key = None;
    for candidate in candidates {
        let key = candidate.planned.source_key();
        if previous_key == Some(key) {
            return Err(planning_failure(
                project_root,
                target,
                format!("import batch contains source `{key}` more than once"),
            ));
        }
        previous_key = Some(key);
        if let Some(first) = ids.insert(candidate.planned.asset_id, key) {
            return Err(planning_failure(
                project_root,
                target,
                format!(
                    "import batch sources `{first}` and `{key}` share primary asset {}",
                    candidate.planned.asset_id
                ),
            ));
        }
    }
    Ok(())
}

fn planning_failure(
    project_root: &Path,
    target: &acacia_asset::ImportTarget,
    message: impl Into<String>,
) -> ImportFailure {
    project_failure(
        project_root,
        target,
        ImportFailurePhase::Evaluation,
        ImportFailureKind::InvalidAction,
        AssetRegistryError::Import(message.into()),
    )
}

fn project_source_key(reference: &str) -> Option<AssetKey> {
    let key = AssetKey::parse(reference.to_owned()).ok()?;
    (key.scheme() == "project")
        .then(|| AssetKey::project(key.path_without_scheme()).ok())
        .flatten()
}

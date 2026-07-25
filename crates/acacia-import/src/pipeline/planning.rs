use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetKey, AssetRegistryError, ImportActionIdentity, ImportAnalysis, ImportAnalyzeRequest,
};
use acacia_core::{AssetId, DependencyGraph, DependencyGraphError};
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use super::failure::{action_failure, project_failure, source_failure};
use super::ImportPipeline;

mod claims;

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
}

pub(super) struct ImportBatchPlan {
    actions: Vec<Option<PlannedImport>>,
    graph: DependencyGraph,
}

impl ImportBatchPlan {
    pub(super) fn into_schedule_parts(self) -> (Vec<Option<PlannedImport>>, DependencyGraph) {
        (self.actions, self.graph)
    }

    #[cfg(test)]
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
    pub(super) fn plan_import_batch(&mut self) -> Result<ImportBatchPlan, ImportFailure> {
        let before_registry = self.registry.clone();
        let before_manifest = self.manifest.clone();
        let result = self.plan_import_batch_transaction();
        if result.is_err() {
            self.registry = before_registry;
            self.manifest = before_manifest;
        }
        result
    }

    fn plan_import_batch_transaction(&mut self) -> Result<ImportBatchPlan, ImportFailure> {
        let files = self.discover_importable_files()?;
        let registered = files
            .iter()
            .map(|path| self.register_import(path))
            .collect::<Result<Vec<_>, _>>()?;
        let mut candidates = registered
            .into_iter()
            .map(|source| self.analyze_registered_import(source))
            .collect::<Result<Vec<_>, _>>()?;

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
            &self.registry,
            &self.manifest,
            &self.project_root,
            &self.target,
        )
    }

    pub(super) fn prepare_single_import(
        &mut self,
        path: &Path,
    ) -> Result<PlannedImport, ImportFailure> {
        let registered = self.register_import(path)?;
        self.analyze_registered_import(registered)
            .map(|candidate| candidate.planned)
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
                    &path,
                    &self.target,
                    Some(&source_key),
                    Some(asset_id),
                    Some(&importer_id),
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

fn build_batch_plan(
    mut candidates: Vec<Candidate>,
    claimed_candidates: &BTreeMap<AssetKey, AssetId>,
    registry: &acacia_asset::AssetRegistry,
    manifest: &acacia_asset::ImportManifest,
    project_root: &Path,
    target: &acacia_asset::ImportTarget,
) -> Result<ImportBatchPlan, ImportFailure> {
    let index_by_source = candidates
        .iter()
        .enumerate()
        .map(|(index, candidate)| (candidate.planned.source_key().clone(), index))
        .collect::<BTreeMap<_, _>>();
    let index_by_primary = candidates
        .iter()
        .enumerate()
        .map(|(index, candidate)| (candidate.planned.asset_id, index))
        .collect::<HashMap<_, _>>();
    let claimed_source_by_id = claimed_candidates
        .iter()
        .map(|(source, asset_id)| (*asset_id, source.clone()))
        .collect::<HashMap<_, _>>();
    let mut edges = BTreeSet::new();

    for consumer in 0..candidates.len() {
        let dependencies = candidates[consumer]
            .planned
            .planning_action
            .asset_dependencies()
            .to_vec();
        for dependency in dependencies {
            let owner = resolve_dependency_owner(
                dependency.asset_id(),
                dependency.references(),
                &index_by_source,
                &index_by_primary,
                claimed_candidates,
                &claimed_source_by_id,
                registry,
                manifest,
                project_root,
                target,
            )?;
            let Some(producer) = owner else {
                continue;
            };
            if producer == consumer {
                return Err(planning_failure(
                    project_root,
                    target,
                    format!(
                        "import source `{}` depends on its own output {}",
                        candidates[consumer].planned.source_key(),
                        dependency.asset_id()
                    ),
                ));
            }
            edges.insert((producer, consumer));
            candidates[consumer]
                .planned
                .internal_dependencies
                .push(dependency.asset_id());
        }
        candidates[consumer]
            .planned
            .internal_dependencies
            .sort_by_key(AssetId::uuid);
        candidates[consumer].planned.internal_dependencies.dedup();
    }

    let graph = DependencyGraph::try_from_edges(candidates.len(), edges).map_err(|error| {
        planning_failure(
            project_root,
            target,
            format!("import batch dependency graph is invalid: {error}"),
        )
    })?;
    if let Err(DependencyGraphError::Cycle { blocked }) = graph.topological_order() {
        let sources = blocked
            .into_iter()
            .map(|index| candidates[index].planned.source_key().to_string())
            .collect::<Vec<_>>();
        return Err(planning_failure(
            project_root,
            target,
            format!(
                "import batch cannot order cyclic dependencies blocking [{}]",
                sources.join(", ")
            ),
        ));
    }

    Ok(ImportBatchPlan {
        actions: candidates
            .into_iter()
            .map(|candidate| Some(candidate.planned))
            .collect(),
        graph,
    })
}

#[allow(clippy::too_many_arguments)]
fn resolve_dependency_owner(
    dependency: AssetId,
    references: &[String],
    index_by_source: &BTreeMap<AssetKey, usize>,
    index_by_primary: &HashMap<AssetId, usize>,
    claimed_candidates: &BTreeMap<AssetKey, AssetId>,
    claimed_source_by_id: &HashMap<AssetId, AssetKey>,
    registry: &acacia_asset::AssetRegistry,
    manifest: &acacia_asset::ImportManifest,
    project_root: &Path,
    target: &acacia_asset::ImportTarget,
) -> Result<Option<usize>, ImportFailure> {
    let mut owners = BTreeSet::new();
    let mut missing_imported_source = claimed_source_by_id.get(&dependency).cloned();

    if let Some(index) = index_by_primary.get(&dependency) {
        owners.insert(*index);
    }
    for reference in references {
        if let Some(source) = project_source_key(reference) {
            collect_source_owner(
                &source,
                index_by_source,
                claimed_candidates,
                &mut owners,
                &mut missing_imported_source,
            );
            if registry
                .lookup_by_key(&source)
                .is_some_and(|entry| entry.importer().is_some())
                && !index_by_source.contains_key(&source)
            {
                missing_imported_source.get_or_insert(source);
            }
        }
    }
    if let Some(entry) = registry.lookup(dependency) {
        if let Some(source) = project_source_key(entry.key().as_str()) {
            collect_source_owner(
                &source,
                index_by_source,
                claimed_candidates,
                &mut owners,
                &mut missing_imported_source,
            );
            let source_entry = registry.lookup_by_key(&source).unwrap_or(entry);
            if source_entry.importer().is_some() && !index_by_source.contains_key(&source) {
                missing_imported_source.get_or_insert(source);
            }
        }
    }
    if let Some(record) = manifest.record_for_output(dependency) {
        let source = record.action.primary().source_key().clone();
        collect_source_owner(
            &source,
            index_by_source,
            claimed_candidates,
            &mut owners,
            &mut missing_imported_source,
        );
        if !index_by_source.contains_key(&source) {
            missing_imported_source.get_or_insert(source);
        }
    }

    if owners.len() > 1 {
        let sources = owners
            .iter()
            .map(|index| {
                index_by_source
                    .iter()
                    .find(|(_, candidate)| *candidate == index)
                    .unwrap()
                    .0
            })
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        return Err(planning_failure(
            project_root,
            target,
            format!(
                "asset dependency {dependency} resolves to conflicting import sources [{}]",
                sources.join(", ")
            ),
        ));
    }
    if let Some(owner) = owners.into_iter().next() {
        return Ok(Some(owner));
    }
    if let Some(source) = missing_imported_source {
        return Err(planning_failure(
            project_root,
            target,
            format!(
                "asset dependency {dependency} requires importer-managed source `{source}` outside the batch"
            ),
        ));
    }
    Ok(None)
}

fn collect_source_owner(
    source: &AssetKey,
    index_by_source: &BTreeMap<AssetKey, usize>,
    claimed_candidates: &BTreeMap<AssetKey, AssetId>,
    owners: &mut BTreeSet<usize>,
    missing_imported_source: &mut Option<AssetKey>,
) {
    if let Some(index) = index_by_source.get(source) {
        owners.insert(*index);
    } else if claimed_candidates.contains_key(source) {
        missing_imported_source.get_or_insert_with(|| source.clone());
    }
}

fn project_source_key(reference: &str) -> Option<AssetKey> {
    let key = AssetKey::parse(reference.to_owned()).ok()?;
    (key.scheme() == "project")
        .then(|| AssetKey::project(key.path_without_scheme()).ok())
        .flatten()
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

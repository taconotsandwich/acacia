use std::collections::BTreeSet;
use std::path::PathBuf;

use acacia_asset::{AssetKey, AssetRegistryError};
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use super::failure::{FailingSource, source_failure};
use super::{ImportPipeline, PublishedImportGraph, current_source_key};

impl ImportPipeline {
    pub(super) fn authoritative_selected_source_keys(
        &self,
        selected: &BTreeSet<PathBuf>,
    ) -> Result<BTreeSet<AssetKey>, ImportFailure> {
        let graph = PublishedImportGraph::from_manifest(&self.manifest, &self.registry);
        let mut retained = BTreeSet::new();
        for path in selected {
            let registry_path = self
                .registry_asset_path(path)
                .map_err(|error| selected_source_failure(path, &self.target, ImportFailureKind::InvalidInput, error))?;
            let source_key = AssetKey::project(&registry_path).map_err(|error| {
                selected_source_failure(
                    path,
                    &self.target,
                    ImportFailureKind::InvalidInput,
                    AssetRegistryError::InvalidAssetKey(error.to_string()),
                )
            })?;
            let mut owners = graph.owners_for_selected_input(&source_key);
            if self.manifest.get(&source_key).is_some()
                || self
                    .importer_registry
                    .has_importer_for_file(std::path::Path::new(&registry_path))
            {
                owners.insert(source_key.clone());
            }
            if owners.is_empty() {
                return Err(source_failure(
                    FailingSource::at(path),
                    &self.target,
                    ImportFailurePhase::Preparation,
                    ImportFailureKind::InvalidInput,
                    AssetRegistryError::Import(format!(
                        "selected source `{}` has no published import owner",
                        path.display()
                    )),
                ));
            }
            retained.extend(owners);
        }

        graph.retain_dependents(&mut retained);
        graph.retain_prerequisites(&mut retained);
        Ok(retained)
    }

    /// Publishing this target requires all its recorded outputs to be present.
    /// A partial import must therefore also repair lost or corrupt cached
    /// objects, while leaving intact unselected sources and other targets alone.
    pub(super) fn retain_sources_with_invalid_outputs(
        &self,
        retained: &mut BTreeSet<AssetKey>,
    ) -> Result<(), ImportFailure> {
        for record in self.manifest.all_records() {
            let source = current_source_key(record, &self.registry);
            if retained.contains(&source) {
                continue;
            }
            let valid = self.recorded_outputs_are_valid(record).map_err(|error| {
                selected_source_failure(
                    &self.project_root.join(source.path_without_scheme()),
                    &self.target,
                    ImportFailureKind::StoreRejected,
                    error,
                )
            })?;
            if !valid {
                retained.insert(source);
            }
        }
        let graph = PublishedImportGraph::from_manifest(&self.manifest, &self.registry);
        graph.retain_dependents(retained);
        graph.retain_prerequisites(retained);
        Ok(())
    }
}

pub(super) fn expanded_source_paths(source_keys: &BTreeSet<AssetKey>) -> Vec<String> {
    source_keys
        .iter()
        .map(|source| source.path_without_scheme().to_string())
        .collect()
}

fn selected_source_failure(
    path: &std::path::Path,
    target: &acacia_asset::ImportTarget,
    kind: ImportFailureKind,
    error: AssetRegistryError,
) -> ImportFailure {
    source_failure(
        FailingSource::at(path),
        target,
        ImportFailurePhase::Preparation,
        kind,
        error,
    )
}

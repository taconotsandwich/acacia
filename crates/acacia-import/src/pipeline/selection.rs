use std::collections::BTreeSet;
use std::path::PathBuf;

use acacia_asset::{AssetKey, AssetRegistryError};
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use super::failure::{source_failure, FailingSource};
use super::{ImportPipeline, PublishedImportGraph};

impl ImportPipeline {
    pub(super) fn authoritative_selected_source_keys(
        &self,
        selected: &BTreeSet<PathBuf>,
    ) -> Result<BTreeSet<AssetKey>, ImportFailure> {
        let graph = PublishedImportGraph::from_manifest(&self.manifest);
        let mut retained = BTreeSet::new();
        for path in selected {
            let registry_path = self.registry_asset_path(path).map_err(|error| {
                selected_source_failure(path, &self.target, ImportFailureKind::InvalidInput, error)
            })?;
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
                || self.importer_registry.has_importer_for_file(path)
            {
                owners.insert(source_key.clone());
            }
            if owners.is_empty() {
                return Err(source_failure(
                    FailingSource {
                        key: Some(&source_key),
                        ..FailingSource::at(path)
                    },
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

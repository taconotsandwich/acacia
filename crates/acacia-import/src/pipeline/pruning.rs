use std::path::Path;

use acacia_asset::{AssetKey, AssetRegistryError};
use acacia_core::AssetId;
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};
use acacia_project::ignore::ProjectIgnore;

use super::ImportPipeline;
use super::failure::{FailingSource, source_failure};

impl ImportPipeline {
    pub(super) fn deleted_sources(&self) -> Result<Vec<(AssetId, AssetKey)>, ImportFailure> {
        let mut deleted = Vec::new();
        for entry in self.registry.all_entries() {
            let key = entry.key();
            if key.scheme() != "project"
                || key.fragment().is_some()
                || !Path::new(key.path_without_scheme()).starts_with("assets")
            {
                continue;
            }
            let path = self.project_root.join(key.path_without_scheme());
            match path.symlink_metadata() {
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    deleted.push((entry.id(), key.clone()));
                }
                Err(error) => {
                    return Err(source_failure(
                        FailingSource::at(&path),
                        &self.target,
                        ImportFailurePhase::Preparation,
                        ImportFailureKind::IO,
                        AssetRegistryError::IO(error),
                    ));
                }
            }
        }
        Ok(deleted)
    }

    /// Primary project sources matched by `.acaciaignore` that still have an
    /// import record in this target's manifest.
    pub(super) fn ignored_manifest_sources(&self, ignore: &ProjectIgnore) -> Vec<AssetKey> {
        if ignore.is_empty() {
            return Vec::new();
        }
        self.registry
            .all_entries()
            .iter()
            .filter_map(|entry| {
                let key = entry.key();
                if key.scheme() != "project"
                    || key.fragment().is_some()
                    || !Path::new(key.path_without_scheme()).starts_with("assets")
                {
                    return None;
                }
                if ignore.is_ignored_relative(key.path_without_scheme(), false) && self.manifest.get(key).is_some() {
                    Some(key.clone())
                } else {
                    None
                }
            })
            .collect()
    }

    // Only a full successful discovery authorizes reconciliation. A disabled
    // importer, a hidden source, an unselected file, or an ignored file that
    // still exists on disk is not a deletion: ignored sources keep their
    // registry entries (ids, labels, subassets) while their import records are
    // removed from this target's manifest.
    pub(super) fn prune_deleted_sources(&mut self, ignore: &ProjectIgnore) -> Result<(), ImportFailure> {
        let deleted = self.deleted_sources()?;
        for (id, key) in deleted {
            self.registry.remove_source_or_subasset(id);
            self.manifest.remove_source(&key);
            self.importer_registry.source_hashes().forget(&key);
        }
        for key in self.ignored_manifest_sources(ignore) {
            self.manifest.remove_source(&key);
        }
        Ok(())
    }
}

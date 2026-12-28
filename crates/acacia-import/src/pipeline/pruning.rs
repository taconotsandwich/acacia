use std::path::Path;

use acacia_asset::{AssetKey, AssetRegistryError};
use acacia_core::AssetId;
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};
use acacia_project::ignore::ProjectIgnore;

use super::ImportPipeline;
use super::failure::{FailingSource, source_failure};

impl ImportPipeline {
    pub(super) fn deleted_sources(&self, ignore: &ProjectIgnore) -> Result<Vec<(AssetId, AssetKey)>, ImportFailure> {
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
            if ignore.is_ignored(&path, false) {
                deleted.push((entry.id(), key.clone()));
                continue;
            }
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

    // Only a full successful discovery authorizes reconciliation. A disabled
    // importer, a hidden source, or an unselected file is not a deletion, while
    // a source matched by `.acaciaignore` is pruned alongside deleted files.
    pub(super) fn prune_deleted_sources(&mut self, ignore: &ProjectIgnore) -> Result<(), ImportFailure> {
        let deleted = self.deleted_sources(ignore)?;
        for (id, key) in deleted {
            self.registry.remove_source_or_subasset(id);
            self.manifest.remove_source(&key);
        }
        Ok(())
    }
}

use std::path::Path;

use acacia_asset::{AssetRegistryError, ImportTarget, ProjectImportStore};

use super::DevelopmentCatalog;
use crate::{AssetError, AssetProvider, AssetServer, CatalogEntry, GroupDescriptor};

/// Mount one published import generation and target for an editor Play session.
/// Later imports cannot change the catalog or payload identities of that session.
pub fn mount_project_imports(
    server: &mut AssetServer,
    project_root: &Path,
    target: ImportTarget,
) -> Result<(), AssetRegistryError> {
    let store = ProjectImportStore::open(project_root)?;
    let Some(manifest) = store.manifest(&target) else {
        return Ok(());
    };
    let group = format!(
        "project-import://{}/{}",
        store
            .generation_sha256()
            .expect("a manifest belongs to a generation"),
        target.cache_key()
    );
    let mut catalog = DevelopmentCatalog::new();
    for record in manifest.all_records() {
        for output in &record.outputs {
            let source = store.registry().lookup(output.asset_id).ok_or_else(|| {
                AssetRegistryError::Import(format!(
                    "imported asset {} has no registry entry",
                    output.asset_id
                ))
            })?;
            catalog.register(
                output.asset_id,
                &output.type_name,
                &group,
                Some(source.key().as_str()),
            );
            let entry = catalog.entries.last_mut().expect("registered entry");
            entry.dependencies = output.dependencies.clone();
            entry.labels = source.labels().to_vec();
        }
    }
    server.add_catalog(catalog);
    server.add_provider(ImportProvider {
        store,
        target,
        group,
    });
    Ok(())
}

struct ImportProvider {
    store: ProjectImportStore,
    target: ImportTarget,
    group: String,
}

impl AssetProvider for ImportProvider {
    fn can_serve(&self, group: &GroupDescriptor) -> bool {
        group.file == self.group
    }

    fn fetch(&self, _group: &GroupDescriptor, entry: &CatalogEntry) -> Result<Vec<u8>, AssetError> {
        self.store
            .read_output(&self.target, entry.asset_id)
            .map_err(|error| {
                AssetError::Provider(format!("read imported asset {}: {error}", entry.asset_id))
            })?
            .ok_or_else(|| {
                AssetError::NotFound(format!(
                    "asset {} has no output for {}",
                    entry.asset_id,
                    self.target.cache_key()
                ))
            })
    }
}

#[cfg(test)]
#[path = "../tests/project_import.rs"]
mod tests;

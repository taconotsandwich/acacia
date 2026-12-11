use alloc::sync::Arc;

use acacia_asset::{AssetRegistryError, ImportTarget, ProjectImportStore};

use super::DevelopmentCatalog;
use crate::{AssetError, AssetProvider, AssetServer, CatalogEntry, GroupDescriptor};

/// Mount one published import snapshot and target. It remains pinned until the
/// caller explicitly mounts another snapshot. Replacing a mount updates tracked
/// assets through the loader's normal dependency and event processing.
///
/// Rejects stores that carry no manifest for `target`; a published empty
/// manifest for `target` is valid and mounts an empty catalog.
pub fn mount_project_imports(
    server: &mut AssetServer,
    store: Arc<ProjectImportStore>,
    target: ImportTarget,
) -> Result<(), AssetRegistryError> {
    let manifest = store.manifest(&target).ok_or_else(|| {
        AssetRegistryError::Import(format!(
            "project import store at {} has no manifest for target {}",
            store.root().display(),
            target.cache_key()
        ))
    })?;
    let group = format!(
        "project-import://{}/{}",
        store
            .generation_sha256()
            .map(ToString::to_string)
            .unwrap_or_else(|| "empty".into()),
        target.cache_key()
    );
    let mut catalog = DevelopmentCatalog::new();
    for record in manifest.all_records() {
        for output in &record.outputs {
            let source = store.registry().lookup(output.asset_id).ok_or_else(|| {
                AssetRegistryError::Import(format!("imported asset {} has no registry entry", output.asset_id))
            })?;
            catalog.register(output.asset_id, &output.type_name, &group, Some(source.key().as_str()));
            let entry = catalog.entries.last_mut().expect("registered entry");
            entry.dependencies = output.dependencies.clone();
            entry.labels = source.labels().to_vec();
        }
    }
    let provider = ImportProvider {
        store: store.clone(),
        target: target.clone(),
        group,
    };
    server.replace_project_imports(store, target, catalog, provider);
    Ok(())
}

struct ImportProvider {
    store: Arc<ProjectImportStore>,
    target: ImportTarget,
    group: String,
}

impl AssetProvider for ImportProvider {
    fn can_serve(&self, group: &GroupDescriptor, entry: &CatalogEntry) -> bool {
        group.file == self.group
            && self
                .store
                .manifest(&self.target)
                .and_then(|manifest| manifest.output(entry.asset_id))
                .is_some()
    }

    fn fetch(&self, _group: &GroupDescriptor, entry: &CatalogEntry) -> Result<Vec<u8>, AssetError> {
        self.store
            .read_output(&self.target, entry.asset_id)
            .map_err(|error| AssetError::Provider(format!("read imported asset {}: {error}", entry.asset_id)))?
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

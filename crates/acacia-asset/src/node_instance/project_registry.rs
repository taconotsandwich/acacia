use std::io;
use std::path::PathBuf;

use crate::{FailedLoad, ImportTarget, ProjectImportStore};

use super::{ResolvedNodeInstanceSource, resolve_node_instance_source};

/// Node-instance resolver pinned to one immutable project-import generation.
pub struct ProjectNodeInstanceSourceResolver {
    project_root: PathBuf,
    target: ImportTarget,
    store: ProjectImportStore,
}

impl ProjectNodeInstanceSourceResolver {
    pub fn open(project_root: impl Into<PathBuf>, target: ImportTarget) -> Result<Self, io::Error> {
        let project_root = project_root.into();
        let store = ProjectImportStore::open(&project_root).map_err(store_error)?;
        Ok(Self {
            project_root,
            target,
            store,
        })
    }

    pub fn from_store(project_root: impl Into<PathBuf>, target: ImportTarget, store: ProjectImportStore) -> Self {
        Self {
            project_root: project_root.into(),
            target,
            store,
        }
    }

    pub fn resolve(&self, source_path: &str) -> Result<ResolvedNodeInstanceSource, io::Error> {
        resolve_node_instance_source(&self.project_root, &self.store, &self.target, source_path)
    }

    pub fn store(&self) -> &ProjectImportStore {
        &self.store
    }

    /// The failed load of the imported node output `source_path` names,
    /// which `message` reports, or `None` when no published output backs it.
    pub fn failed_load(&self, source_path: &str, message: impl Into<String>) -> Option<FailedLoad> {
        let asset_id = self.store.registry().lookup_by_path(source_path)?.id();
        self.store.failed_load(&self.target, asset_id, message)
    }
}

fn store_error(error: crate::AssetRegistryError) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("cannot open project import store: {error}"),
    )
}

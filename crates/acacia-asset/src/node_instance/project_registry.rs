use std::io;
use std::path::PathBuf;

use crate::{ImportTarget, ProjectImportStore};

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

    pub fn from_store(
        project_root: impl Into<PathBuf>,
        target: ImportTarget,
        store: ProjectImportStore,
    ) -> Self {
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
}

fn store_error(error: crate::AssetRegistryError) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("cannot open project import store: {error}"),
    )
}

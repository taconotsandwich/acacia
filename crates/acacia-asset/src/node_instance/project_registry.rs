use std::io;
use std::path::{Path, PathBuf};

use crate::AssetRegistry;

use super::{resolve_node_instance_source, NodeInstanceAsset, ResolvedNodeInstanceSource};

pub struct ProjectNodeInstanceSourceResolver {
    project_root: PathBuf,
    cache_dir: PathBuf,
    profile: String,
    registry: AssetRegistry,
}

impl ProjectNodeInstanceSourceResolver {
    pub fn new(
        project_root: impl Into<PathBuf>,
        cache_dir: impl Into<PathBuf>,
        profile: impl Into<String>,
        registry: AssetRegistry,
    ) -> Self {
        Self {
            project_root: project_root.into(),
            cache_dir: cache_dir.into(),
            profile: profile.into(),
            registry,
        }
    }

    pub fn resolve(&mut self, source_path: &str) -> Result<ResolvedNodeInstanceSource, io::Error> {
        let entries = self
            .registry
            .all_entries()
            .iter()
            .map(|entry| NodeInstanceAsset {
                id: entry.id,
                path: entry.path.as_str(),
            })
            .collect::<Vec<_>>();
        resolve_node_instance_source(
            &self.project_root,
            &self.cache_dir,
            &self.profile,
            &entries,
            source_path,
        )
    }
}

pub fn load_project_asset_registry(project_root: &Path) -> Result<AssetRegistry, io::Error> {
    let registry_path = project_root.join("assets.registry");
    let source = match std::fs::read_to_string(&registry_path) {
        Ok(source) => source,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(AssetRegistry::new());
        }
        Err(error) => {
            return Err(io::Error::new(
                error.kind(),
                format!(
                    "cannot read asset registry at {}: {error}",
                    registry_path.display()
                ),
            ));
        }
    };
    AssetRegistry::from_toml(&source).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "cannot parse asset registry at {}: {error}",
                registry_path.display()
            ),
        )
    })
}

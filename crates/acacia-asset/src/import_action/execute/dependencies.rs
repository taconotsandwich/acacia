use std::path::Component;

use super::*;
use crate::{AssetRegistryError, hash_bytes};

impl ImportExecuteRequest {
    /// Execution-local locations of the immutable objects declared in the action.
    /// These locations never contribute to the portable action/cache identity.
    pub fn with_dependency_objects(
        mut self,
        objects: HashMap<AssetId, PathBuf>,
    ) -> Result<Self, ImportExecuteRequestError> {
        self.dependency_objects = objects;
        self.validate_dependency_objects()?;
        Ok(self)
    }

    /// Read exactly the dependency content whose digest was captured by analysis.
    pub fn read_asset_dependency(&self, asset_id: AssetId) -> Result<Vec<u8>, AssetRegistryError> {
        let fail = |reason: &str| {
            AssetRegistryError::Import(format!(
                "{} dependency {asset_id}: {reason}",
                self.source_path()
            ))
        };
        let dependency = self
            .asset_dependencies()
            .iter()
            .find(|dependency| dependency.asset_id() == asset_id)
            .ok_or_else(|| fail("was not declared by import analysis"))?;
        let expected = dependency
            .object_sha256()
            .ok_or_else(|| fail("has no imported object; import its source first"))?;
        let path = self
            .dependency_objects
            .get(&asset_id)
            .ok_or_else(|| fail("has no object available to this execution"))?;
        let bytes = std::fs::read(path)
            .map_err(|error| fail(&format!("could not read {}: {error}", path.display())))?;
        let actual = hash_bytes(&bytes);
        if &actual != expected {
            return Err(fail(&format!(
                "object digest changed: expected {expected}, read {actual}"
            )));
        }
        Ok(bytes)
    }

    pub(super) fn validate_dependency_objects(&self) -> Result<(), ImportExecuteRequestError> {
        for (asset_id, path) in &self.dependency_objects {
            let invalid = |reason| ImportExecuteRequestError::InvalidDependencyObject {
                asset_id: *asset_id,
                reason,
            };
            let dependency = self
                .asset_dependencies()
                .iter()
                .find(|dependency| dependency.asset_id() == *asset_id)
                .ok_or_else(|| invalid("the asset was not declared by analysis"))?;
            if dependency.object_sha256().is_none() {
                return Err(invalid("the dependency has no pinned content digest"));
            }
            if !path.is_absolute()
                || path
                    .components()
                    .any(|component| matches!(component, Component::CurDir | Component::ParentDir))
            {
                return Err(invalid(
                    "the object location must be an absolute normalized path",
                ));
            }
        }
        Ok(())
    }
}

//! Project `.acaciaignore` loading and matching.
//!
//! Uses gitignore rules via [`acacia_fs::IgnoreRules`] across the project root
//! and non-ignored subdirectories so import, file watchers, and packaging share
//! one definition of ignored project paths.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
};

use acacia_asset::{AssetRegistry, RegistryEntry};
use acacia_core::AssetId;
pub use acacia_fs::{IgnoreError, IgnoreRules};

use crate::manifest::ProjectManifest;

/// Name of the gitignore-syntax ignore file recognized at the project root and
/// in subdirectories.
pub const ACACIA_IGNORE_FILE: &str = ".acaciaignore";

/// Generated directories and the import store skipped when scanning for nested
/// `.acaciaignore` files.
const PROJECT_IGNORE_SKIP_DIRS: &[&str] = &[
    acacia_paths::PROJECT_BUILDS_DIR,
    acacia_paths::PROJECT_MACHINE_LOCAL_DIR,
    "imports",
    "target",
    "bin",
    "obj",
];

/// Compiled `.acaciaignore` rules rooted at one project directory.
#[derive(Clone, Debug)]
pub struct ProjectIgnore {
    rules: Arc<IgnoreRules>,
}

impl ProjectIgnore {
    /// An empty rule set rooted at `project_root` that ignores nothing.
    #[must_use]
    pub fn empty(project_root: impl Into<PathBuf>) -> Self {
        Self {
            rules: Arc::new(IgnoreRules::empty(project_root, ACACIA_IGNORE_FILE)),
        }
    }

    /// Load `.acaciaignore` files from `project_root` and its non-ignored
    /// subdirectories.
    ///
    /// A missing `.acaciaignore` is normal and produces an empty rule set.
    pub fn load(project_root: &Path) -> Result<Self, IgnoreError> {
        let skip_paths = project_skip_paths(project_root);
        let rules =
            IgnoreRules::from_root_skipping(project_root, ACACIA_IGNORE_FILE, PROJECT_IGNORE_SKIP_DIRS, &skip_paths)?;
        Ok(Self { rules: Arc::new(rules) })
    }

    /// The underlying shared [`IgnoreRules`] handle for directory walks.
    #[must_use]
    pub fn rules(&self) -> &Arc<IgnoreRules> {
        &self.rules
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// Whether `path` names a `.acaciaignore` file inside this project.
    #[must_use]
    pub fn is_ignore_file(&self, path: &Path) -> bool {
        self.rules.is_ignore_file(path)
    }

    /// Whether `path` (project-relative or under the project root) is ignored.
    ///
    /// Top-level `*.acaprj` project manifests and `.acaciaignore` files can
    /// never be ignored.
    #[must_use]
    pub fn is_ignored(&self, path: &Path, is_dir: bool) -> bool {
        if self.rules.is_empty() {
            return false;
        }
        if !is_dir && self.is_protected_file(path) {
            return false;
        }
        self.rules.is_ignored(path, is_dir)
    }

    /// Whether a slash-separated project-relative path (such as
    /// `"assets/raw/hero.psd"`) is ignored.
    #[must_use]
    pub fn is_ignored_relative(&self, rel_path: &str, is_dir: bool) -> bool {
        self.is_ignored(Path::new(rel_path), is_dir)
    }

    /// Return the project-relative source path of `entry` when it is a project
    /// asset (or subasset) ignored by `.acaciaignore`.
    #[must_use]
    pub fn ignored_registry_entry_path<'a>(&self, entry: &'a RegistryEntry) -> Option<&'a str> {
        if self.rules.is_empty() {
            return None;
        }
        let key = entry.key();
        if key.scheme() != "project" {
            return None;
        }
        let path = key.path_without_scheme();
        let source_path = path.split('#').next().unwrap_or(path);
        self.is_ignored_relative(source_path, false).then_some(source_path)
    }

    /// Return an in-memory copy of `registry` with every ignored project entry
    /// (and its subassets) removed. Never committed back to the import store.
    #[must_use]
    pub fn filter_registry(&self, registry: &AssetRegistry) -> AssetRegistry {
        if self.rules.is_empty() {
            return registry.clone();
        }
        let mut filtered = registry.clone();
        let primary_ids: Vec<AssetId> = filtered
            .all_entries()
            .iter()
            .filter(|entry| entry.key().fragment().is_none() && self.ignored_registry_entry_path(entry).is_some())
            .map(RegistryEntry::id)
            .collect();
        for id in primary_ids {
            filtered.remove_source_or_subasset(id);
        }
        let remaining_subassets: Vec<AssetId> = filtered
            .all_entries()
            .iter()
            .filter(|entry| self.ignored_registry_entry_path(entry).is_some())
            .map(RegistryEntry::id)
            .collect();
        for id in remaining_subassets {
            filtered.remove_source_or_subasset(id);
        }
        filtered
    }

    /// Validate node `instance` paths and referenced asset ids against these
    /// `.acaciaignore` rules, returning one diagnostic per ignored reference.
    #[must_use]
    pub fn validate_node_references<'a>(
        &self,
        instances: impl IntoIterator<Item = (&'a str, &'a str)>,
        asset_refs: impl IntoIterator<Item = (AssetId, String)>,
        registry: Option<&AssetRegistry>,
    ) -> Vec<String> {
        if self.rules.is_empty() {
            return Vec::new();
        }
        let mut issues = Vec::new();
        for (node_name, instance) in instances {
            let base = instance.split('#').next().unwrap_or(instance);
            if self.is_ignored_relative(base, false) {
                issues.push(format!(
                    "node '{node_name}': instance '{instance}' is ignored by .acaciaignore"
                ));
            }
        }
        if let Some(registry) = registry {
            let mut reported = HashSet::new();
            for (asset_id, location) in asset_refs {
                if let Some(entry) = registry.lookup(asset_id)
                    && let Some(source_path) = self.ignored_registry_entry_path(entry)
                    && reported.insert((location.clone(), asset_id))
                {
                    issues.push(format!(
                        "asset {asset_id} ('{source_path}') referenced by '{location}' is ignored by .acaciaignore"
                    ));
                }
            }
        }
        issues
    }

    fn is_protected_file(&self, path: &Path) -> bool {
        if self.rules.is_ignore_file(path) {
            return true;
        }
        let rel = path
            .strip_prefix(self.rules.root())
            .ok()
            .or_else(|| {
                self.rules
                    .canonical_root()
                    .and_then(|canon| path.strip_prefix(canon).ok())
            })
            .or_else(|| (!path.is_absolute()).then_some(path));
        if let Some(rel) = rel {
            let trimmed = rel.strip_prefix(".").unwrap_or(rel);
            if trimmed.parent().is_none_or(|parent| parent.as_os_str().is_empty())
                && crate::manifest::is_project_manifest_path(trimmed)
            {
                return true;
            }
        }
        false
    }
}

fn project_skip_paths(project_root: &Path) -> Vec<PathBuf> {
    let Ok(manifest) = ProjectManifest::load(project_root) else {
        return Vec::new();
    };
    manifest
        .native_plugins
        .values()
        .filter_map(|plugin| plugin.crate_path().map(PathBuf::from))
        .collect()
}

#[cfg(test)]
#[path = "tests/ignore/mod.rs"]
mod tests;

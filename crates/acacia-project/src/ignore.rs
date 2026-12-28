//! Project `.acaciaignore` loading and matching.
//!
//! Uses gitignore rules via [`acacia_fs::IgnoreRules`] across the project root
//! and non-ignored subdirectories so import, file watchers, and packaging share
//! one definition of ignored project paths.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub use acacia_fs::{IgnoreError, IgnoreRules};

use crate::manifest::ProjectManifest;

/// Name of the gitignore-syntax ignore file recognized at the project root and
/// in subdirectories.
pub const ACACIA_IGNORE_FILE: &str = ".acaciaignore";

/// Generated directories skipped when scanning for nested `.acaciaignore` files.
const PROJECT_IGNORE_SKIP_DIRS: &[&str] = &[acacia_paths::PROJECT_BUILDS_DIR, "caches", "target", "bin", "obj"];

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
    /// The project manifest (`acacia.toml`) and `.acaciaignore` files can never
    /// be ignored.
    #[must_use]
    pub fn is_ignored(&self, path: &Path, is_dir: bool) -> bool {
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

    fn is_protected_file(&self, path: &Path) -> bool {
        if self.rules.is_ignore_file(path) {
            return true;
        }
        let rel = path
            .strip_prefix(self.rules.root())
            .ok()
            .or_else(|| (!path.is_absolute()).then_some(path));
        if let Some(rel) = rel {
            let trimmed = rel.strip_prefix(".").unwrap_or(rel);
            if trimmed == Path::new("acacia.toml") {
                return true;
            }
        }
        if let Ok(canon_root) = std::fs::canonicalize(self.rules.root())
            && let Ok(rel) = path.strip_prefix(&canon_root)
            && rel == Path::new("acacia.toml")
        {
            return true;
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

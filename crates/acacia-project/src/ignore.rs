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
        let rules = IgnoreRules::from_root(project_root, ACACIA_IGNORE_FILE, PROJECT_IGNORE_SKIP_DIRS)?;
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
    #[must_use]
    pub fn is_ignored(&self, path: &Path, is_dir: bool) -> bool {
        self.rules.is_ignored(path, is_dir)
    }

    /// Whether a slash-separated project-relative path (such as
    /// `"assets/raw/hero.psd"`) is ignored.
    #[must_use]
    pub fn is_ignored_relative(&self, rel_path: &str, is_dir: bool) -> bool {
        self.rules.is_ignored(Path::new(rel_path), is_dir)
    }
}

#[cfg(test)]
#[path = "tests/ignore/mod.rs"]
mod tests;

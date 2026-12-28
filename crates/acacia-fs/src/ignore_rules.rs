use std::{
    collections::BTreeMap,
    error::Error,
    ffi::OsStr,
    fmt, fs, io,
    path::{Component, Path, PathBuf},
};

use ignore::gitignore::{Gitignore, GitignoreBuilder};

#[derive(Debug)]
pub enum IgnoreError {
    ReadDir { path: PathBuf, source: io::Error },
    ReadFile { path: PathBuf, source: io::Error },
    ParseRule { path: PathBuf, detail: String },
}

impl fmt::Display for IgnoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadDir { path, source } => write!(f, "failed to read directory {}: {source}", path.display()),
            Self::ReadFile { path, source } => write!(f, "failed to read ignore file {}: {source}", path.display()),
            Self::ParseRule { path, detail } => write!(f, "invalid ignore rule in {}: {detail}", path.display()),
        }
    }
}

impl Error for IgnoreError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::ReadDir { source, .. } | Self::ReadFile { source, .. } => Some(source),
            Self::ParseRule { .. } => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum MatchDecision {
    None,
    Ignored,
    Whitelisted,
}

/// Compiled gitignore-style rules loaded from a custom ignore file (such as
/// `.acaciaignore`) at `root` and any non-ignored subdirectory below it.
#[derive(Clone, Debug)]
pub struct IgnoreRules {
    root: PathBuf,
    canonical_root: Option<PathBuf>,
    filename: String,
    matchers: BTreeMap<PathBuf, Gitignore>,
}

impl IgnoreRules {
    /// An empty rule set rooted at `root` for `filename` that ignores nothing.
    #[must_use]
    pub fn empty(root: impl Into<PathBuf>, filename: impl Into<String>) -> Self {
        let root = root.into();
        let canonical_root = fs::canonicalize(&root).ok().filter(|canon| canon != &root);
        Self {
            root,
            canonical_root,
            filename: filename.into(),
            matchers: BTreeMap::new(),
        }
    }

    /// Load every `filename` under `root`, following gitignore precedence:
    /// rules in deeper directories override shallower ones, and ignored,
    /// hidden, symlinked or `skip_dirs` directories are not descended into.
    ///
    /// # Errors
    ///
    /// Returns [`IgnoreError`] when a directory or ignore file cannot be read
    /// or when an ignore file contains an invalid pattern.
    pub fn from_root(root: &Path, filename: &str, skip_dirs: &[&str]) -> Result<Self, IgnoreError> {
        Self::from_root_skipping(root, filename, skip_dirs, &[])
    }

    /// Like [`Self::from_root`], additionally skipping any root-relative
    /// directory paths listed in `skip_paths` without inspecting them.
    ///
    /// # Errors
    ///
    /// Returns [`IgnoreError`] when a directory or ignore file cannot be read
    /// or when an ignore file contains an invalid pattern.
    pub fn from_root_skipping(
        root: &Path,
        filename: &str,
        skip_dirs: &[&str],
        skip_paths: &[PathBuf],
    ) -> Result<Self, IgnoreError> {
        let mut rules = Self::empty(root.to_path_buf(), filename.to_owned());
        let normalized_skips: Vec<PathBuf> = skip_paths.iter().filter_map(|path| normalize_relative(path)).collect();
        rules.load_dir(root, Path::new(""), skip_dirs, &normalized_skips)?;
        Ok(rules)
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    #[must_use]
    pub fn canonical_root(&self) -> Option<&Path> {
        self.canonical_root.as_deref()
    }

    #[must_use]
    pub fn filename(&self) -> &str {
        &self.filename
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.matchers.is_empty()
    }

    /// Whether `path` names an ignore file belonging to this root (either as
    /// a root-relative path or an absolute path under `root`).
    #[must_use]
    pub fn is_ignore_file(&self, path: &Path) -> bool {
        if path.file_name() != Some(OsStr::new(&self.filename)) {
            return false;
        }
        self.relative_path(path).is_some()
    }

    /// Whether `path` (root-relative or under `root`) is ignored by these rules.
    ///
    /// Matches full gitignore ancestor semantics: once a parent directory is
    /// ignored, paths below it remain ignored regardless of deeper `!` rules.
    #[must_use]
    pub fn is_ignored(&self, path: &Path, is_dir: bool) -> bool {
        if self.matchers.is_empty() {
            return false;
        }
        let Some(rel) = self.relative_path(path) else {
            return false;
        };
        if rel.as_os_str().is_empty() {
            return false;
        }
        let mut ancestor = PathBuf::new();
        let components: Vec<_> = rel.components().collect();
        for component in &components[..components.len() - 1] {
            ancestor.push(component.as_os_str());
            if self.match_single(&ancestor, true) == MatchDecision::Ignored {
                return true;
            }
        }
        self.match_single(&rel, is_dir) == MatchDecision::Ignored
    }

    fn load_dir(
        &mut self,
        dir: &Path,
        rel_dir: &Path,
        skip_dirs: &[&str],
        skip_paths: &[PathBuf],
    ) -> Result<(), IgnoreError> {
        let is_subdir = !rel_dir.as_os_str().is_empty();
        let ignore_path = dir.join(&self.filename);
        match fs::metadata(&ignore_path) {
            Ok(meta) if meta.is_file() => {
                let matcher = parse_ignore_file(dir, &ignore_path)?;
                self.matchers.insert(rel_dir.to_path_buf(), matcher);
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) if is_subdir && error.kind() == io::ErrorKind::PermissionDenied => return Ok(()),
            Err(source) => {
                return Err(IgnoreError::ReadFile {
                    path: ignore_path,
                    source,
                });
            }
        }

        let mut subdirs = Vec::new();
        let read_dir = match fs::read_dir(dir) {
            Ok(read_dir) => read_dir,
            Err(error)
                if is_subdir && matches!(error.kind(), io::ErrorKind::PermissionDenied | io::ErrorKind::NotFound) =>
            {
                return Ok(());
            }
            Err(source) => {
                return Err(IgnoreError::ReadDir {
                    path: dir.to_path_buf(),
                    source,
                });
            }
        };
        for entry in read_dir {
            let entry = entry.map_err(|source| IgnoreError::ReadDir {
                path: dir.to_path_buf(),
                source,
            })?;
            let file_type = match entry.file_type() {
                Ok(file_type) => file_type,
                Err(error)
                    if is_subdir
                        && matches!(error.kind(), io::ErrorKind::PermissionDenied | io::ErrorKind::NotFound) =>
                {
                    continue;
                }
                Err(source) => {
                    return Err(IgnoreError::ReadDir {
                        path: entry.path(),
                        source,
                    });
                }
            };
            if !file_type.is_dir() {
                continue;
            }
            let name = entry.file_name();
            if name.as_encoded_bytes().starts_with(b".")
                || skip_dirs.iter().any(|skipped| OsStr::new(skipped) == name.as_os_str())
            {
                continue;
            }
            let child_rel = rel_dir.join(&name);
            if skip_paths.iter().any(|skipped| skipped == &child_rel) {
                continue;
            }
            if self.match_single(&child_rel, true) == MatchDecision::Ignored {
                continue;
            }
            subdirs.push((entry.path(), child_rel));
        }
        subdirs.sort_by(|left, right| left.1.cmp(&right.1));
        for (child_path, child_rel) in subdirs {
            self.load_dir(&child_path, &child_rel, skip_dirs, skip_paths)?;
        }
        Ok(())
    }

    fn match_single(&self, rel: &Path, is_dir: bool) -> MatchDecision {
        let mut cursor = rel.parent();
        while let Some(dir) = cursor {
            if let Some(matcher) = self.matchers.get(dir) {
                let below = rel.strip_prefix(dir).expect("parent is a prefix of rel");
                let candidate = matcher.path().join(below);
                match matcher.matched(&candidate, is_dir) {
                    ignore::Match::Ignore(_) => return MatchDecision::Ignored,
                    ignore::Match::Whitelist(_) => return MatchDecision::Whitelisted,
                    ignore::Match::None => {}
                }
            }
            cursor = dir.parent();
        }
        MatchDecision::None
    }

    fn relative_path(&self, path: &Path) -> Option<PathBuf> {
        let stripped = if let Ok(rel) = path.strip_prefix(&self.root) {
            rel
        } else if let Some(canon) = self.canonical_root.as_deref()
            && let Ok(rel) = path.strip_prefix(canon)
        {
            rel
        } else if !path.is_absolute() {
            path
        } else {
            return None;
        };
        normalize_relative(stripped)
    }
}

fn normalize_relative(path: &Path) -> Option<PathBuf> {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => normalized.push(part),
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(normalized)
}

fn parse_ignore_file(dir: &Path, ignore_path: &Path) -> Result<Gitignore, IgnoreError> {
    let mut builder = GitignoreBuilder::new(dir);
    if let Some(error) = builder.add(ignore_path) {
        return Err(convert_ignore_error(ignore_path, error));
    }
    builder
        .build()
        .map_err(|error| convert_ignore_error(ignore_path, error))
}

fn convert_ignore_error(ignore_path: &Path, error: ignore::Error) -> IgnoreError {
    if error.io_error().is_some() {
        IgnoreError::ReadFile {
            path: ignore_path.to_path_buf(),
            source: error.into_io_error().expect("I/O error was inspected"),
        }
    } else {
        IgnoreError::ParseRule {
            path: ignore_path.to_path_buf(),
            detail: error.to_string(),
        }
    }
}

#[cfg(test)]
#[path = "tests/ignore_rules/mod.rs"]
mod tests;

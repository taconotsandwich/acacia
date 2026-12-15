//! The workspace packages whose own sources, tests included, test a platform
//! cfg that can tell two hosts apart. Their tests can give a different result
//! on each host; the packages they depend on do not count.

use std::{
    collections::BTreeMap,
    fmt, io,
    path::{Path, PathBuf},
};

use acacia_dev_support::WorkspaceMetadataError;
use syn::buffer::{Cursor, TokenBuffer};

use crate::source_modules::ModuleTree;

#[derive(Debug)]
pub enum PlatformCfgsError {
    WorkspaceMetadata(WorkspaceMetadataError),
    TargetOutsideWorkspace { path: PathBuf },
    ModuleTree { errors: Vec<String> },
    ReadSource { path: PathBuf, source: io::Error },
    UnownedRoot { root: PathBuf },
}

impl fmt::Display for PlatformCfgsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WorkspaceMetadata(error) => error.fmt(f),
            Self::TargetOutsideWorkspace { path } => write!(f, "{} is outside the workspace", path.display()),
            Self::ModuleTree { errors } => write!(f, "workspace module tree: {errors:?}"),
            Self::ReadSource { path, source } => write!(f, "read {}: {source}", path.display()),
            Self::UnownedRoot { root } => write!(f, "no package owns {}", root.display()),
        }
    }
}

impl std::error::Error for PlatformCfgsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::WorkspaceMetadata(error) => Some(error),
            Self::ReadSource { source, .. } => Some(source),
            Self::TargetOutsideWorkspace { .. } | Self::ModuleTree { .. } | Self::UnownedRoot { .. } => None,
        }
    }
}

impl From<WorkspaceMetadataError> for PlatformCfgsError {
    fn from(error: WorkspaceMetadataError) -> Self {
        Self::WorkspaceMetadata(error)
    }
}

/// The cfg options whose value depends on the platform a build is for.
const PLATFORM_CFGS: &[&str] = &[
    "target_os",
    "target_family",
    "target_arch",
    "target_vendor",
    "target_env",
    "unix",
    "windows",
];

/// The platform cfg atoms that name only targets no host is, so they cannot
/// tell two hosts apart.
const TARGET_ONLY_CFGS: &[(&str, &str)] = &[
    ("target_arch", "wasm32"),
    ("target_family", "wasm"),
    ("target_os", "none"),
    ("target_os", "unknown"),
];

/// Each workspace package whose own sources test a platform cfg, with the
/// first such cfg and the file that holds it, given the workspace module tree.
pub fn platform_cfgs(root: &Path, tree: &ModuleTree) -> Result<BTreeMap<String, String>, PlatformCfgsError> {
    let metadata = acacia_dev_support::workspace_metadata(root)?;
    let mut packages = BTreeMap::new();
    for package in metadata
        .packages
        .iter()
        .filter(|package| metadata.workspace_members.contains(&package.id))
    {
        for target in &package.targets {
            let file = target
                .src_path
                .as_std_path()
                .strip_prefix(root)
                .map_err(|_| PlatformCfgsError::TargetOutsideWorkspace {
                    path: target.src_path.as_std_path().to_path_buf(),
                })?;
            packages.insert(file.to_path_buf(), package.name.to_string());
        }
    }
    if !tree.errors.is_empty() {
        return Err(PlatformCfgsError::ModuleTree {
            errors: tree.errors.iter().cloned().collect(),
        });
    }
    let mut file_cfgs = BTreeMap::new();
    for file in &tree.reached {
        let source = std::fs::read_to_string(root.join(file)).map_err(|source| PlatformCfgsError::ReadSource {
            path: file.clone(),
            source,
        })?;
        if let Some(cfg) = platform_cfg(&source) {
            file_cfgs.insert(file, cfg);
        }
    }
    let mut cfgs = BTreeMap::new();
    for placement in &tree.placements {
        if let Some(cfg) = file_cfgs.get(&placement.file) {
            let package = packages
                .get(&placement.root)
                .ok_or_else(|| PlatformCfgsError::UnownedRoot {
                    root: placement.root.clone(),
                })?;
            cfgs.entry(package.clone())
                .or_insert_with(|| format!("tests `{cfg}` in {}", placement.file.display()));
        }
    }
    Ok(cfgs)
}

/// The first `cfg(..)`, `cfg!(..)` or `cfg_attr(..)` in `source` whose
/// predicate names a platform cfg.
pub fn platform_cfg(source: &str) -> Option<String> {
    // Tokenizing is the slow part, and a source that never spells a platform
    // cfg holds none.
    if !source.contains("cfg") || !PLATFORM_CFGS.iter().any(|name| source.contains(name)) {
        return None;
    }
    let tokens = TokenBuffer::new2(source.parse().ok()?);
    first_platform_cfg(tokens.begin())
}

fn first_platform_cfg(mut cursor: Cursor<'_>) -> Option<String> {
    while let Some((_, next)) = cursor.token_tree() {
        if let Some((ident, after)) = cursor.ident()
            && (ident == "cfg" || ident == "cfg_attr")
        {
            let after = after
                .punct()
                .filter(|(punct, _)| punct.as_char() == '!')
                .map_or(after, |(_, after)| after);
            if let Some((inside, ..)) = after.any_group()
                && names_platform(inside, ident == "cfg_attr")
            {
                return Some(format!("{ident}({})", inside.token_stream()));
            }
        }
        if let Some((inside, ..)) = cursor.any_group()
            && let Some(found) = first_platform_cfg(inside)
        {
            return Some(found);
        }
        cursor = next;
    }
    None
}

/// Whether a predicate names a platform cfg other than a target-only atom. A
/// `cfg_attr` predicate ends at its first comma, before the attributes it adds.
fn names_platform(mut cursor: Cursor<'_>, cfg_attr: bool) -> bool {
    while let Some((_, next)) = cursor.token_tree() {
        if cfg_attr && cursor.punct().is_some_and(|(punct, _)| punct.as_char() == ',') {
            return false;
        }
        if let Some((ident, after)) = cursor.ident()
            && PLATFORM_CFGS.iter().any(|name| ident == name)
        {
            match after_target_only(&ident.to_string(), after) {
                Some(after) => {
                    cursor = after;
                    continue;
                }
                None => return true,
            }
        }
        if let Some((inside, ..)) = cursor.any_group()
            && names_platform(inside, false)
        {
            return true;
        }
        cursor = next;
    }
    false
}

/// The cursor past `= "<value>"` when that value makes `name` a target-only
/// atom.
fn after_target_only<'a>(name: &str, cursor: Cursor<'a>) -> Option<Cursor<'a>> {
    let (_, cursor) = cursor.punct().filter(|(punct, _)| punct.as_char() == '=')?;
    let (value, cursor) = cursor.literal()?;
    let value = value.to_string();
    TARGET_ONLY_CFGS
        .iter()
        .any(|(option, target)| *option == name && value == format!("\"{target}\""))
        .then_some(cursor)
}

#[cfg(test)]
#[path = "tests/platform_cfgs.rs"]
mod tests;

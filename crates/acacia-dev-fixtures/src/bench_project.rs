//! Shared fixture-copy and path helpers for benchmark examples.

use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub enum BenchProjectError {
    WorkspaceRootNotFound,
    MissingManifest {
        path: PathBuf,
    },
    MissingAssetsDir {
        path: PathBuf,
    },
    CreateDir {
        path: PathBuf,
        source: io::Error,
    },
    ReadDir {
        path: PathBuf,
        source: io::Error,
    },
    ReadDirEntry {
        path: PathBuf,
        source: io::Error,
    },
    InspectFileType {
        path: PathBuf,
        source: io::Error,
    },
    CopyFile {
        from: PathBuf,
        to: PathBuf,
        source: io::Error,
    },
}

impl fmt::Display for BenchProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WorkspaceRootNotFound => f.write_str("resolve workspace root from CARGO_MANIFEST_DIR"),
            Self::MissingManifest { path } | Self::MissingAssetsDir { path } => {
                write!(f, "sample project is missing {}", path.display())
            }
            Self::CreateDir { path, source } => write!(f, "create project directory {}: {source}", path.display()),
            Self::ReadDir { path, source } => write!(f, "read directory {}: {source}", path.display()),
            Self::ReadDirEntry { path, source } => write!(f, "read directory entry in {}: {source}", path.display()),
            Self::InspectFileType { path, source } => write!(f, "inspect file type {}: {source}", path.display()),
            Self::CopyFile { from, to, source } => {
                write!(f, "copy {} to {}: {source}", from.display(), to.display())
            }
        }
    }
}

impl std::error::Error for BenchProjectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::CreateDir { source, .. }
            | Self::ReadDir { source, .. }
            | Self::ReadDirEntry { source, .. }
            | Self::InspectFileType { source, .. }
            | Self::CopyFile { source, .. } => Some(source),
            Self::WorkspaceRootNotFound | Self::MissingManifest { .. } | Self::MissingAssetsDir { .. } => None,
        }
    }
}

/// Workspace-relative path to the minimal `acacia-core` sample project.
pub const SAMPLE_CORE_REL: &str = "samples/sample-core";

const SKIPPED_PROJECT_ENTRIES: &[&str] = &[
    ".acacia",
    ".git",
    ".gitattributes",
    ".gitconfig",
    ".gitignore",
    "builds",
    "caches",
    "hooks",
    "target",
];

/// Resolves the repository root from `CARGO_MANIFEST_DIR`.
pub fn workspace_root() -> Result<PathBuf, BenchProjectError> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .ok_or(BenchProjectError::WorkspaceRootNotFound)
}

/// Validates that `project_dir` contains `acacia.toml` and `assets/`.
pub fn validate_project_layout(project_dir: &Path) -> Result<(), BenchProjectError> {
    let manifest = project_dir.join("acacia.toml");
    if !manifest.is_file() {
        return Err(BenchProjectError::MissingManifest { path: manifest });
    }
    let assets_dir = project_dir.join("assets");
    if !assets_dir.is_dir() {
        return Err(BenchProjectError::MissingAssetsDir { path: assets_dir });
    }
    Ok(())
}

/// Recursively copies a project directory without ambient caches, builds, or
/// version-control metadata so every benchmark run starts from clean inputs.
pub fn copy_clean_project_tree(source: &Path, destination: &Path) -> Result<(), BenchProjectError> {
    fs::create_dir_all(destination).map_err(|err| BenchProjectError::CreateDir {
        path: destination.to_path_buf(),
        source: err,
    })?;
    for entry in fs::read_dir(source).map_err(|err| BenchProjectError::ReadDir {
        path: source.to_path_buf(),
        source: err,
    })? {
        let entry = entry.map_err(|err| BenchProjectError::ReadDirEntry {
            path: source.to_path_buf(),
            source: err,
        })?;
        let file_name = entry.file_name();
        let name = file_name.to_string_lossy();
        if SKIPPED_PROJECT_ENTRIES.contains(&name.as_ref()) {
            continue;
        }
        let source_path = entry.path();
        let destination_path = destination.join(&file_name);
        let file_type = entry.file_type().map_err(|err| BenchProjectError::InspectFileType {
            path: source_path.clone(),
            source: err,
        })?;
        if file_type.is_dir() {
            copy_clean_project_tree(&source_path, &destination_path)?;
        } else if file_type.is_file() {
            fs::copy(&source_path, &destination_path).map_err(|err| BenchProjectError::CopyFile {
                from: source_path,
                to: destination_path,
                source: err,
            })?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/bench_project/mod.rs"]
mod tests;

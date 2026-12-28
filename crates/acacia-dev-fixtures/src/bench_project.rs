//! Shared fixture-copy and path helpers for benchmark examples.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug, thiserror::Error)]
pub enum BenchProjectError {
    #[error("resolve workspace root from CARGO_MANIFEST_DIR")]
    WorkspaceRootNotFound,
    #[error("sample project is missing a unique <name>.acaprj manifest in {}", path.display())]
    MissingManifest { path: PathBuf },
    #[error("sample project is missing {}", path.display())]
    MissingAssetsDir { path: PathBuf },
    #[error("create project directory {}: {source}", path.display())]
    CreateDir {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("read directory {}: {source}", path.display())]
    ReadDir {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("read directory entry in {}: {source}", path.display())]
    ReadDirEntry {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("inspect file type {}: {source}", path.display())]
    InspectFileType {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("copy {} to {}: {source}", from.display(), to.display())]
    CopyFile {
        from: PathBuf,
        to: PathBuf,
        #[source]
        source: io::Error,
    },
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

/// Validates that `project_dir` contains a unique `<name>.acaprj` manifest and `assets/`.
pub fn validate_project_layout(project_dir: &Path) -> Result<(), BenchProjectError> {
    let mut manifests = 0usize;
    let entries = fs::read_dir(project_dir).map_err(|source| BenchProjectError::ReadDir {
        path: project_dir.to_path_buf(),
        source,
    })?;
    for entry in entries {
        let entry = entry.map_err(|source| BenchProjectError::ReadDirEntry {
            path: project_dir.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with('.') && name.ends_with(".acaprj") && path.is_file() {
            manifests += 1;
        }
    }
    if manifests != 1 {
        return Err(BenchProjectError::MissingManifest {
            path: project_dir.to_path_buf(),
        });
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

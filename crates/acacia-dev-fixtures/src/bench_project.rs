//! Shared fixture-copy and path helpers for benchmark examples.

use std::fs;
use std::path::{Path, PathBuf};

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
pub fn workspace_root() -> Result<PathBuf, String> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .ok_or_else(|| "resolve workspace root from CARGO_MANIFEST_DIR".to_string())
}

/// Validates that `project_dir` contains `acacia.toml` and `assets/`.
pub fn validate_project_layout(project_dir: &Path) -> Result<(), String> {
    let manifest = project_dir.join("acacia.toml");
    if !manifest.is_file() {
        return Err(format!("sample project is missing {}", manifest.display()));
    }
    let assets_dir = project_dir.join("assets");
    if !assets_dir.is_dir() {
        return Err(format!("sample project is missing {}", assets_dir.display()));
    }
    Ok(())
}

/// Recursively copies a project directory without ambient caches, builds, or
/// version-control metadata so every benchmark run starts from clean inputs.
pub fn copy_clean_project_tree(source: &Path, destination: &Path) -> Result<(), String> {
    fs::create_dir_all(destination)
        .map_err(|err| format!("create project directory {}: {err}", destination.display()))?;
    for entry in fs::read_dir(source).map_err(|err| format!("read directory {}: {err}", source.display()))? {
        let entry = entry.map_err(|err| format!("read directory entry in {}: {err}", source.display()))?;
        let file_name = entry.file_name();
        let name = file_name.to_string_lossy();
        if SKIPPED_PROJECT_ENTRIES.contains(&name.as_ref()) {
            continue;
        }
        let source_path = entry.path();
        let destination_path = destination.join(&file_name);
        let file_type = entry
            .file_type()
            .map_err(|err| format!("inspect file type {}: {err}", source_path.display()))?;
        if file_type.is_dir() {
            copy_clean_project_tree(&source_path, &destination_path)?;
        } else if file_type.is_file() {
            fs::copy(&source_path, &destination_path).map_err(|err| {
                format!(
                    "copy {} to {}: {err}",
                    source_path.display(),
                    destination_path.display()
                )
            })?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/bench_project/mod.rs"]
mod tests;

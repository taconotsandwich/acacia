use std::path::Path;

use acacia_project::manifest::{
    ProjectDirectoryStatus, dedupe_preserving_order, prepend_recent_unique, validate_project_directory,
};
use serde::{Deserialize, Serialize};

use super::{MAX_RECENTS, RecentProjectEntry};

#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct RecentProjectsFile {
    #[serde(default)]
    pub(super) projects: Vec<RecentProjectEntry>,
}

pub(super) fn load_recent_projects_from_path(path: &Path) -> Vec<RecentProjectEntry> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|content| toml::from_str::<RecentProjectsFile>(&content).ok())
        .map(|file| dedupe_preserving_order(file.projects, Some(MAX_RECENTS), |entry| entry.path.clone()))
        .unwrap_or_default()
}

pub(super) fn record_recent_project_at_path(path: &Path, name: &str, project_dir: &Path) -> std::io::Result<()> {
    let canonical_dir = project_dir.canonicalize()?;
    let project_path = canonical_dir.display().to_string();
    let mut projects = load_recent_projects_from_path(path);
    prepend_recent_unique(
        &mut projects,
        RecentProjectEntry {
            name: name.to_string(),
            path: project_path,
        },
        MAX_RECENTS,
        |existing, inserted| existing.path == inserted.path,
    );

    write_recent_projects_to_path(path, projects)
}

pub(super) fn remove_recent_project_at_path(path: &Path, project_dir: &Path) -> std::io::Result<bool> {
    let target_paths = removable_project_paths(project_dir);
    let mut removed = false;
    let projects = load_recent_projects_from_path(path)
        .into_iter()
        .filter(|entry| {
            let keep = !target_paths.iter().any(|target| target == &entry.path);
            removed |= !keep;
            keep
        })
        .collect::<Vec<_>>();

    if removed {
        write_recent_projects_to_path(path, projects)?;
    }

    Ok(removed)
}

pub(super) fn prune_unavailable_recent_projects_at_path(path: &Path) -> std::io::Result<Vec<RecentProjectEntry>> {
    let projects = load_recent_projects_from_path(path)
        .into_iter()
        .filter(|entry| validate_project_directory(Path::new(&entry.path)) == ProjectDirectoryStatus::Valid)
        .collect::<Vec<_>>();
    write_recent_projects_to_path(path, projects.clone())?;
    Ok(projects)
}

pub(super) fn write_recent_projects_to_path(path: &Path, projects: Vec<RecentProjectEntry>) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let content = toml::to_string(&RecentProjectsFile { projects })
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    std::fs::write(path, content)
}

fn removable_project_paths(project_dir: &Path) -> Vec<String> {
    let mut paths = Vec::new();
    paths.push(project_dir.display().to_string());
    if let Ok(canonical_dir) = project_dir.canonicalize() {
        let canonical = canonical_dir.display().to_string();
        if !paths.iter().any(|path| path == &canonical) {
            paths.push(canonical);
        }
    }
    paths
}

#[cfg(test)]
#[path = "../tests/recent/storage/mod.rs"]
mod tests;

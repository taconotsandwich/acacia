use std::path::{Path, PathBuf};

use acacia_paths::AcaciaPaths;
use serde::{Deserialize, Serialize};

use super::{RecentProjectEntry, RecentProjectStatus, MAX_RECENTS};

#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct RecentProjectsFile {
    #[serde(default)]
    pub(super) projects: Vec<RecentProjectEntry>,
}

pub(super) fn load_recent_projects_from_path(path: &Path) -> Vec<RecentProjectEntry> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|content| toml::from_str::<RecentProjectsFile>(&content).ok())
        .map(|file| normalize_entries(file.projects))
        .unwrap_or_default()
}

pub(super) fn record_recent_project_at_path(
    path: &Path,
    name: &str,
    project_dir: &Path,
) -> std::io::Result<()> {
    let canonical_dir = project_dir.canonicalize()?;
    let project_path = canonical_dir.display().to_string();
    let mut projects = load_recent_projects_from_path(path)
        .into_iter()
        .filter(|entry| entry.path != project_path)
        .collect::<Vec<_>>();
    projects.insert(
        0,
        RecentProjectEntry {
            name: name.to_string(),
            path: project_path,
        },
    );
    projects.truncate(MAX_RECENTS);

    write_recent_projects_to_path(path, projects)
}

pub(super) fn remove_recent_project_at_path(
    path: &Path,
    project_dir: &Path,
) -> std::io::Result<bool> {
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

pub(super) fn prune_unavailable_recent_projects_at_path(
    path: &Path,
) -> std::io::Result<Vec<RecentProjectEntry>> {
    let projects = load_recent_projects_from_path(path)
        .into_iter()
        .filter(|entry| {
            validate_recent_project_at_path(Path::new(&entry.path)) == RecentProjectStatus::Valid
        })
        .collect::<Vec<_>>();
    write_recent_projects_to_path(path, projects.clone())?;
    Ok(projects)
}

pub(super) fn write_recent_projects_to_path(
    path: &Path,
    projects: Vec<RecentProjectEntry>,
) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let content = toml::to_string(&RecentProjectsFile { projects })
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    std::fs::write(path, content)
}

pub(super) fn recents_path_for_runtime() -> Option<PathBuf> {
    AcaciaPaths::discover()
        .ok()
        .map(|paths| paths.editor_recents_file())
}

pub(super) fn validate_recent_project_at_path(project_dir: &Path) -> RecentProjectStatus {
    if !project_dir.is_dir() {
        return RecentProjectStatus::DirectoryMissing;
    }

    if !project_dir.join("acacia.toml").is_file() {
        return RecentProjectStatus::ManifestMissing;
    }

    match acacia_project::manifest::ProjectManifest::load(project_dir) {
        Ok(_) => RecentProjectStatus::Valid,
        Err(_) => RecentProjectStatus::ManifestInvalid,
    }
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

fn normalize_entries(projects: Vec<RecentProjectEntry>) -> Vec<RecentProjectEntry> {
    let mut normalized = Vec::new();
    for project in projects {
        if normalized
            .iter()
            .any(|entry: &RecentProjectEntry| entry.path == project.path)
        {
            continue;
        }
        normalized.push(project);
        if normalized.len() == MAX_RECENTS {
            break;
        }
    }
    normalized
}

#[cfg(test)]
#[path = "../tests/recent/storage/mod.rs"]
mod tests;

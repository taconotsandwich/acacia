use std::{
    cell::RefCell,
    path::{Path, PathBuf},
};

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
    TEST_RECENTS_PATH.with(|path| {
        path.borrow()
            .clone()
            .or_else(|| dirs::config_dir().map(default_recents_path))
    })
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

thread_local! {
    static TEST_RECENTS_PATH: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

fn default_recents_path(base: PathBuf) -> PathBuf {
    base.join("acacia").join("editor-recents.toml")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_recent_projects_file() {
        let file = RecentProjectsFile {
            projects: vec![RecentProjectEntry {
                name: "sample".to_string(),
                path: "/tmp/sample".to_string(),
            }],
        };

        let content = toml::to_string(&file).unwrap();
        let parsed: RecentProjectsFile = toml::from_str(&content).unwrap();

        assert_eq!(parsed.projects[0].name, "sample");
        assert_eq!(parsed.projects[0].path, "/tmp/sample");
    }

    #[test]
    fn record_recent_project_persists_canonical_path_and_dedupes() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("project");
        std::fs::create_dir(&project).unwrap();
        let recents = temp.path().join("recents.toml");

        record_recent_project_at_path(&recents, "sample", &project).unwrap();
        record_recent_project_at_path(&recents, "sample", &project.join(".")).unwrap();
        let projects = load_recent_projects_from_path(&recents);

        assert_eq!(projects.len(), 1);
        assert_eq!(
            projects[0].path,
            project.canonicalize().unwrap().display().to_string()
        );
    }

    #[test]
    fn record_recent_project_truncates_to_max_entries() {
        let temp = tempfile::tempdir().unwrap();
        let recents = temp.path().join("recents.toml");

        for index in 0..(MAX_RECENTS + 2) {
            let project = temp.path().join(format!("project-{index}"));
            std::fs::create_dir(&project).unwrap();
            record_recent_project_at_path(&recents, &format!("project-{index}"), &project).unwrap();
        }

        let projects = load_recent_projects_from_path(&recents);
        assert_eq!(projects.len(), MAX_RECENTS);
        assert_eq!(projects[0].name, format!("project-{}", MAX_RECENTS + 1));
    }

    #[test]
    fn load_recent_projects_ignores_invalid_config() {
        let temp = tempfile::tempdir().unwrap();
        let recents = temp.path().join("recents.toml");
        std::fs::write(&recents, "not = [valid").unwrap();

        assert!(load_recent_projects_from_path(&recents).is_empty());
    }

    #[test]
    fn remove_recent_project_deletes_matching_canonical_path() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("project");
        std::fs::create_dir(&project).unwrap();
        let other = temp.path().join("other");
        std::fs::create_dir(&other).unwrap();
        let recents = temp.path().join("recents.toml");

        record_recent_project_at_path(&recents, "project", &project).unwrap();
        record_recent_project_at_path(&recents, "other", &other).unwrap();

        assert!(remove_recent_project_at_path(&recents, &project.join(".")).unwrap());
        let projects = load_recent_projects_from_path(&recents);

        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].name, "other");
        assert!(!remove_recent_project_at_path(&recents, &project).unwrap());
    }

    #[test]
    fn clear_recent_projects_persists_empty_file() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("project");
        std::fs::create_dir(&project).unwrap();
        let recents = temp.path().join("recents.toml");

        record_recent_project_at_path(&recents, "project", &project).unwrap();
        write_recent_projects_to_path(&recents, Vec::new()).unwrap();

        assert!(load_recent_projects_from_path(&recents).is_empty());
    }

    #[test]
    fn validate_recent_project_reports_manifest_status() {
        let temp = tempfile::tempdir().unwrap();
        let valid_project = temp.path().join("valid");
        acacia_project::scaffold::create_project(
            &valid_project,
            "valid",
            acacia_project::scaffold::ScaffoldOptions::default(),
        )
        .unwrap();
        let manifest_missing = temp.path().join("manifest-missing");
        std::fs::create_dir(&manifest_missing).unwrap();
        let invalid_manifest = temp.path().join("invalid");
        std::fs::create_dir(&invalid_manifest).unwrap();
        std::fs::write(invalid_manifest.join("acacia.toml"), "bad = [").unwrap();

        assert_eq!(
            validate_recent_project_at_path(&valid_project),
            RecentProjectStatus::Valid
        );
        assert_eq!(
            validate_recent_project_at_path(&manifest_missing),
            RecentProjectStatus::ManifestMissing
        );
        assert_eq!(
            validate_recent_project_at_path(&invalid_manifest),
            RecentProjectStatus::ManifestInvalid
        );
        assert_eq!(
            validate_recent_project_at_path(&temp.path().join("missing")),
            RecentProjectStatus::DirectoryMissing
        );
    }

    #[test]
    fn prune_unavailable_recent_projects_removes_broken_entries() {
        let temp = tempfile::tempdir().unwrap();
        let valid_project = temp.path().join("valid");
        acacia_project::scaffold::create_project(
            &valid_project,
            "valid",
            acacia_project::scaffold::ScaffoldOptions::default(),
        )
        .unwrap();
        let broken_project = temp.path().join("broken");
        std::fs::create_dir(&broken_project).unwrap();
        let recents = temp.path().join("recents.toml");
        write_recent_projects_to_path(
            &recents,
            vec![
                RecentProjectEntry {
                    name: "valid".to_string(),
                    path: valid_project.display().to_string(),
                },
                RecentProjectEntry {
                    name: "broken".to_string(),
                    path: broken_project.display().to_string(),
                },
                RecentProjectEntry {
                    name: "missing".to_string(),
                    path: temp.path().join("missing").display().to_string(),
                },
            ],
        )
        .unwrap();

        let projects = prune_unavailable_recent_projects_at_path(&recents).unwrap();

        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].name, "valid");
        assert_eq!(load_recent_projects_from_path(&recents), projects);
    }
}

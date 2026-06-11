use std::{
    cell::RefCell,
    path::{Path, PathBuf},
};

use acacia_project::manifest::ProjectManifest;
use serde::{Deserialize, Serialize};

use crate::{
    project::{self, EditorProjectError},
    state::EditorState,
};

const MAX_RECENTS: usize = 12;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RecentProjectEntry {
    pub name: String,
    pub path: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RecentProjectStatus {
    Valid,
    DirectoryMissing,
    ManifestMissing,
    ManifestInvalid,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LauncherProjectAction {
    Opened,
    Created,
    Registered,
    Removed,
    Cleared,
    Pruned,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LauncherProjectResult {
    pub action: LauncherProjectAction,
    pub project: Option<RecentProjectEntry>,
    pub recent_projects: Vec<RecentProjectEntry>,
    pub message: String,
}

#[derive(Debug, thiserror::Error)]
pub enum LauncherServiceError {
    #[error("launcher project path is empty")]
    EmptyPath,

    #[error("launcher project path '{0}' is invalid")]
    InvalidPath(String),

    #[error(transparent)]
    Project(#[from] EditorProjectError),

    #[error(transparent)]
    Manifest(#[from] acacia_project::manifest::ManifestError),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Clone, Debug, Default)]
pub struct LauncherService {
    recents_path: Option<PathBuf>,
}

impl LauncherService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_recents_path(path: impl Into<PathBuf>) -> Self {
        Self {
            recents_path: Some(path.into()),
        }
    }

    pub fn recent_projects(&self) -> Vec<RecentProjectEntry> {
        match self.recents_path() {
            Some(path) => load_recent_projects_from_path(&path),
            None => Vec::new(),
        }
    }

    pub fn validate_project_path(&self, path: impl AsRef<Path>) -> RecentProjectStatus {
        let Ok(project_dir) = launcher_project_dir(path.as_ref()) else {
            return RecentProjectStatus::DirectoryMissing;
        };
        validate_recent_project_at_path(&project_dir)
    }

    pub fn open_project(
        &self,
        path: impl AsRef<Path>,
    ) -> Result<LauncherProjectResult, LauncherServiceError> {
        let mut state = EditorState::default();
        let project = project::open_project_into_state(&mut state, path)?;
        self.record_project(
            LauncherProjectAction::Opened,
            project.name,
            project.project_dir,
            "Opened project.",
        )
    }

    pub fn create_project(
        &self,
        path: impl AsRef<Path>,
        template: project::ProjectTemplate,
    ) -> Result<LauncherProjectResult, LauncherServiceError> {
        let mut state = EditorState::default();
        let project = project::create_project_into_state(&mut state, path, template)?;
        self.record_project(
            LauncherProjectAction::Created,
            project.name,
            project.project_dir,
            "Created project.",
        )
    }

    pub fn register_existing_project(
        &self,
        path: impl AsRef<Path>,
    ) -> Result<LauncherProjectResult, LauncherServiceError> {
        let project_dir = launcher_project_dir(path.as_ref())?;
        let manifest = ProjectManifest::load(&project_dir)?;
        self.record_project(
            LauncherProjectAction::Registered,
            manifest.project.name,
            project_dir,
            "Registered project.",
        )
    }

    pub fn remove_recent_project(
        &self,
        path: impl AsRef<Path>,
    ) -> Result<LauncherProjectResult, LauncherServiceError> {
        let recents_path = self
            .recents_path()
            .ok_or(LauncherServiceError::InvalidPath(
                "recents path unavailable".to_string(),
            ))?;
        let removed = remove_recent_project_at_path(&recents_path, path.as_ref())?;
        Ok(LauncherProjectResult {
            action: LauncherProjectAction::Removed,
            project: None,
            recent_projects: load_recent_projects_from_path(&recents_path),
            message: if removed {
                "Removed recent project.".to_string()
            } else {
                "Recent project was not present.".to_string()
            },
        })
    }

    pub fn clear_recent_projects(&self) -> Result<LauncherProjectResult, LauncherServiceError> {
        let recents_path = self
            .recents_path()
            .ok_or(LauncherServiceError::InvalidPath(
                "recents path unavailable".to_string(),
            ))?;
        write_recent_projects_to_path(&recents_path, Vec::new())?;
        Ok(LauncherProjectResult {
            action: LauncherProjectAction::Cleared,
            project: None,
            recent_projects: Vec::new(),
            message: "Cleared recent projects.".to_string(),
        })
    }

    pub fn prune_unavailable_recent_projects(
        &self,
    ) -> Result<LauncherProjectResult, LauncherServiceError> {
        let recents_path = self
            .recents_path()
            .ok_or(LauncherServiceError::InvalidPath(
                "recents path unavailable".to_string(),
            ))?;
        let recent_projects = prune_unavailable_recent_projects_at_path(&recents_path)?;
        Ok(LauncherProjectResult {
            action: LauncherProjectAction::Pruned,
            project: None,
            recent_projects,
            message: "Pruned unavailable projects.".to_string(),
        })
    }

    fn record_project(
        &self,
        action: LauncherProjectAction,
        name: String,
        project_dir: PathBuf,
        message: impl Into<String>,
    ) -> Result<LauncherProjectResult, LauncherServiceError> {
        let recents_path = self
            .recents_path()
            .ok_or(LauncherServiceError::InvalidPath(
                "recents path unavailable".to_string(),
            ))?;
        record_recent_project_at_path(&recents_path, &name, &project_dir)?;
        let recent_projects = load_recent_projects_from_path(&recents_path);
        let project = recent_projects
            .iter()
            .find(|entry| Path::new(&entry.path) == project_dir)
            .cloned()
            .or_else(|| {
                let canonical = project_dir.canonicalize().ok()?.display().to_string();
                recent_projects
                    .iter()
                    .find(|entry| entry.path == canonical)
                    .cloned()
            });
        Ok(LauncherProjectResult {
            action,
            project,
            recent_projects,
            message: message.into(),
        })
    }

    fn recents_path(&self) -> Option<PathBuf> {
        self.recents_path.clone().or_else(recents_path_for_runtime)
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct RecentProjectsFile {
    #[serde(default)]
    projects: Vec<RecentProjectEntry>,
}

pub fn load_recent_projects() -> Vec<RecentProjectEntry> {
    let Some(path) = recents_path_for_runtime() else {
        return Vec::new();
    };

    load_recent_projects_from_path(&path)
}

pub fn record_recent_project(name: &str, project_dir: &Path) -> std::io::Result<()> {
    let Some(path) = recents_path_for_runtime() else {
        return Ok(());
    };

    record_recent_project_at_path(&path, name, project_dir)
}

pub fn remove_recent_project(project_dir: &Path) -> std::io::Result<bool> {
    let Some(path) = recents_path_for_runtime() else {
        return Ok(false);
    };

    remove_recent_project_at_path(&path, project_dir)
}

pub fn clear_recent_projects() -> std::io::Result<()> {
    let Some(path) = recents_path_for_runtime() else {
        return Ok(());
    };

    write_recent_projects_to_path(&path, Vec::new())
}

pub fn prune_unavailable_recent_projects() -> std::io::Result<Vec<RecentProjectEntry>> {
    let Some(path) = recents_path_for_runtime() else {
        return Ok(Vec::new());
    };

    prune_unavailable_recent_projects_at_path(&path)
}

pub fn validate_recent_project(project_dir: &Path) -> RecentProjectStatus {
    validate_recent_project_at_path(project_dir)
}

fn load_recent_projects_from_path(path: &Path) -> Vec<RecentProjectEntry> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|content| toml::from_str::<RecentProjectsFile>(&content).ok())
        .map(|file| normalize_entries(file.projects))
        .unwrap_or_default()
}

fn record_recent_project_at_path(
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

fn remove_recent_project_at_path(path: &Path, project_dir: &Path) -> std::io::Result<bool> {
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

fn prune_unavailable_recent_projects_at_path(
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

fn write_recent_projects_to_path(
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

fn validate_recent_project_at_path(project_dir: &Path) -> RecentProjectStatus {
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

fn launcher_project_dir(path: &Path) -> Result<PathBuf, LauncherServiceError> {
    if path.as_os_str().is_empty() {
        return Err(LauncherServiceError::EmptyPath);
    }

    if path.file_name().and_then(|value| value.to_str()) == Some("acacia.toml") {
        let parent = path
            .parent()
            .ok_or_else(|| LauncherServiceError::InvalidPath(path.display().to_string()))?;
        if parent.as_os_str().is_empty() {
            return Err(LauncherServiceError::InvalidPath(
                path.display().to_string(),
            ));
        }
        return Ok(parent.to_path_buf());
    }

    Ok(path.to_path_buf())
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

fn recents_path_for_runtime() -> Option<PathBuf> {
    TEST_RECENTS_PATH.with(|path| {
        path.borrow()
            .clone()
            .or_else(|| dirs::config_dir().map(default_recents_path))
    })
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

    #[test]
    fn launcher_service_opens_and_records_project() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("project");
        let recents = temp.path().join("recents.toml");
        acacia_project::scaffold::create_project(
            &project,
            "project",
            acacia_project::scaffold::ScaffoldOptions::default(),
        )
        .unwrap();
        let service = LauncherService::with_recents_path(&recents);

        let result = service.open_project(project.join("acacia.toml")).unwrap();

        assert_eq!(result.action, LauncherProjectAction::Opened);
        assert_eq!(result.project.unwrap().name, "project");
        assert_eq!(result.recent_projects.len(), 1);
        assert_eq!(
            result.recent_projects[0].path,
            project.canonicalize().unwrap().display().to_string()
        );
    }

    #[test]
    fn launcher_service_creates_and_registers_projects() {
        let temp = tempfile::tempdir().unwrap();
        let created_project = temp.path().join("created");
        let existing_project = temp.path().join("existing");
        let recents = temp.path().join("recents.toml");
        acacia_project::scaffold::create_project(
            &existing_project,
            "existing",
            acacia_project::scaffold::ScaffoldOptions::default(),
        )
        .unwrap();
        let service = LauncherService::with_recents_path(&recents);

        let created = service
            .create_project(&created_project, project::ProjectTemplate::Default)
            .unwrap();
        let registered = service
            .register_existing_project(&existing_project)
            .unwrap();

        assert_eq!(created.action, LauncherProjectAction::Created);
        assert_eq!(registered.action, LauncherProjectAction::Registered);
        assert_eq!(registered.recent_projects.len(), 2);
        assert_eq!(registered.recent_projects[0].name, "existing");
        assert_eq!(registered.recent_projects[1].name, "created");
    }

    #[test]
    fn launcher_service_create_project_threads_template() {
        let temp = tempfile::tempdir().unwrap();
        let default_project = temp.path().join("DefaultGame");
        let two_d_project = temp.path().join("TwoDGame");
        let recents = temp.path().join("recents.toml");
        let service = LauncherService::with_recents_path(&recents);

        let default_result = service
            .create_project(&default_project, project::ProjectTemplate::Default)
            .unwrap();
        let two_d_result = service
            .create_project(&two_d_project, project::ProjectTemplate::Game2D)
            .unwrap();

        // Both creations are recorded in recents (most-recent first).
        assert_eq!(default_result.action, LauncherProjectAction::Created);
        assert_eq!(two_d_result.action, LauncherProjectAction::Created);
        assert_eq!(two_d_result.recent_projects.len(), 2);
        assert_eq!(two_d_result.recent_projects[0].name, "TwoDGame");
        assert_eq!(two_d_result.recent_projects[1].name, "DefaultGame");

        // The template controls C# scaffolding: Default emits scripts, 2D omits them.
        assert!(default_project
            .join("assets/scripts/DefaultGame.csproj")
            .exists());
        assert!(!two_d_project
            .join("assets/scripts/TwoDGame.csproj")
            .exists());
    }

    #[test]
    fn launcher_service_removes_clears_and_prunes_recents() {
        let temp = tempfile::tempdir().unwrap();
        let valid_project = temp.path().join("valid");
        let removed_project = temp.path().join("removed");
        let recents = temp.path().join("recents.toml");
        acacia_project::scaffold::create_project(
            &valid_project,
            "valid",
            acacia_project::scaffold::ScaffoldOptions::default(),
        )
        .unwrap();
        acacia_project::scaffold::create_project(
            &removed_project,
            "removed",
            acacia_project::scaffold::ScaffoldOptions::default(),
        )
        .unwrap();
        let service = LauncherService::with_recents_path(&recents);
        service.register_existing_project(&valid_project).unwrap();
        service.register_existing_project(&removed_project).unwrap();

        let removed = service
            .remove_recent_project(removed_project.join("."))
            .unwrap();
        assert_eq!(removed.action, LauncherProjectAction::Removed);
        assert_eq!(removed.recent_projects.len(), 1);
        assert_eq!(removed.recent_projects[0].name, "valid");

        std::fs::remove_file(valid_project.join("acacia.toml")).unwrap();
        let pruned = service.prune_unavailable_recent_projects().unwrap();
        assert_eq!(pruned.action, LauncherProjectAction::Pruned);
        assert!(pruned.recent_projects.is_empty());

        service.register_existing_project(&removed_project).unwrap();
        let cleared = service.clear_recent_projects().unwrap();
        assert_eq!(cleared.action, LauncherProjectAction::Cleared);
        assert!(cleared.recent_projects.is_empty());
        assert!(service.recent_projects().is_empty());
    }
}

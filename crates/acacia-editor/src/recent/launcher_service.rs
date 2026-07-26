use std::path::{Path, PathBuf};

use acacia_project::manifest::ProjectManifest;

use crate::{
    project::{self, EditorProjectError},
    state::EditorState,
};

use super::{
    storage::{
        load_recent_projects_from_path, prune_unavailable_recent_projects_at_path,
        recents_path_for_runtime, record_recent_project_at_path, remove_recent_project_at_path,
        validate_recent_project_at_path, write_recent_projects_to_path,
    },
    RecentProjectEntry,
};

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
    Project(Box<EditorProjectError>),

    #[error(transparent)]
    Manifest(#[from] acacia_project::manifest::ManifestError),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

impl From<EditorProjectError> for LauncherServiceError {
    fn from(error: EditorProjectError) -> Self {
        Self::Project(Box::new(error))
    }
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
        let (project, _import_service) = project::open_project_into_state(&mut state, path)?;
        self.record_project(
            LauncherProjectAction::Opened,
            project.name,
            project.project_dir,
            "Opened project.",
        )
    }

    pub(crate) fn record_opened_project(
        &self,
        path: impl AsRef<Path>,
    ) -> Result<LauncherProjectResult, LauncherServiceError> {
        self.record_existing_project(
            path.as_ref(),
            LauncherProjectAction::Opened,
            "Opened project.",
        )
    }

    pub fn create_project(
        &self,
        path: impl AsRef<Path>,
        template_id: Option<String>,
    ) -> Result<LauncherProjectResult, LauncherServiceError> {
        let mut state = EditorState::default();
        let (project, _import_service) =
            project::create_project_into_state(&mut state, path, template_id)?;
        self.record_project(
            LauncherProjectAction::Created,
            project.name,
            project.project_dir,
            "Created project.",
        )
    }

    pub(crate) fn record_created_project(
        &self,
        path: impl AsRef<Path>,
    ) -> Result<LauncherProjectResult, LauncherServiceError> {
        self.record_existing_project(
            path.as_ref(),
            LauncherProjectAction::Created,
            "Created project.",
        )
    }

    pub fn register_existing_project(
        &self,
        path: impl AsRef<Path>,
    ) -> Result<LauncherProjectResult, LauncherServiceError> {
        self.record_existing_project(
            path.as_ref(),
            LauncherProjectAction::Registered,
            "Registered project.",
        )
    }

    fn record_existing_project(
        &self,
        path: &Path,
        action: LauncherProjectAction,
        message: &str,
    ) -> Result<LauncherProjectResult, LauncherServiceError> {
        let project_dir = launcher_project_dir(path)?;
        let manifest = ProjectManifest::load(&project_dir)?;
        self.record_project(action, manifest.project.name, project_dir, message)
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

#[cfg(test)]
mod tests {
    use super::*;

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

        let created = service.create_project(&created_project, None).unwrap();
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

        let default_result = service.create_project(&default_project, None).unwrap();
        let two_d_result = service
            .create_project(&two_d_project, Some("2d-minimal".to_string()))
            .unwrap();

        // Both creations are recorded in recents (most-recent first).
        assert_eq!(default_result.action, LauncherProjectAction::Created);
        assert_eq!(two_d_result.action, LauncherProjectAction::Created);
        assert_eq!(two_d_result.recent_projects.len(), 2);
        assert_eq!(two_d_result.recent_projects[0].name, "TwoDGame");
        assert_eq!(two_d_result.recent_projects[1].name, "DefaultGame");

        let default_world =
            std::fs::read_to_string(default_project.join("assets/worlds/main.acacia")).unwrap();
        let two_d_world =
            std::fs::read_to_string(two_d_project.join("assets/worlds/main.acacia")).unwrap();
        assert!(default_world.contains("dimension = \"3d\""));
        assert!(two_d_world.contains("dimension = \"2d\""));
        assert!(!default_project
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

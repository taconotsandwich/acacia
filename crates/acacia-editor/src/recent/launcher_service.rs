use std::path::{Path, PathBuf};

use acacia_project::manifest::ProjectManifest;

use crate::{
    file_stamp::{read_if_changed, FileStamp},
    project::{self, EditorProjectError},
    state::EditorState,
};

use super::{
    storage::{
        load_recent_projects_from_path, prune_unavailable_recent_projects_at_path,
        record_recent_project_at_path, remove_recent_project_at_path,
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

/// Opens, creates and registers projects, and keeps the recent projects in
/// the file it was given.
///
/// A launcher given no file keeps no recent projects: projects still open,
/// create and register, and the list stays empty. The editor's startup is
/// what hands over the user's file, so no other launcher reaches it.
#[derive(Clone, Debug, Default)]
pub struct LauncherService {
    recents_path: Option<PathBuf>,
}

impl LauncherService {
    /// A launcher that keeps no recent projects.
    pub fn new() -> Self {
        Self::default()
    }

    /// A launcher that keeps its recent projects in `path`.
    pub fn with_recents_path(path: impl Into<PathBuf>) -> Self {
        Self {
            recents_path: Some(path.into()),
        }
    }

    pub fn recent_projects(&self) -> Vec<RecentProjectEntry> {
        match self.recents_path() {
            Some(path) => load_recent_projects_from_path(path),
            None => Vec::new(),
        }
    }

    /// The recent projects, unless the file still holds what was read under
    /// `stamp`. Without a recents file there are none, and nothing changes.
    pub fn recent_projects_if_changed(
        &self,
        stamp: &mut Option<FileStamp>,
    ) -> Option<Vec<RecentProjectEntry>> {
        let path = self.recents_path()?;
        read_if_changed(path, stamp, load_recent_projects_from_path)
    }

    pub fn validate_project_path(&self, path: impl AsRef<Path>) -> RecentProjectStatus {
        validate_project_path(path)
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
        let removed = match self.recents_path() {
            Some(recents_path) => remove_recent_project_at_path(recents_path, path.as_ref())?,
            None => false,
        };
        Ok(LauncherProjectResult {
            action: LauncherProjectAction::Removed,
            project: None,
            recent_projects: self.recent_projects(),
            message: if removed {
                "Removed recent project.".to_string()
            } else {
                "Recent project was not present.".to_string()
            },
        })
    }

    pub fn clear_recent_projects(&self) -> Result<LauncherProjectResult, LauncherServiceError> {
        if let Some(recents_path) = self.recents_path() {
            write_recent_projects_to_path(recents_path, Vec::new())?;
        }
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
        let recent_projects = match self.recents_path() {
            Some(recents_path) => prune_unavailable_recent_projects_at_path(recents_path)?,
            None => Vec::new(),
        };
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
        let Some(recents_path) = self.recents_path() else {
            let path = project_dir.canonicalize()?.display().to_string();
            return Ok(LauncherProjectResult {
                action,
                project: Some(RecentProjectEntry { name, path }),
                recent_projects: Vec::new(),
                message: message.into(),
            });
        };
        record_recent_project_at_path(recents_path, &name, &project_dir)?;
        let recent_projects = load_recent_projects_from_path(recents_path);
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

    fn recents_path(&self) -> Option<&Path> {
        self.recents_path.as_deref()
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
#[path = "../tests/recent/launcher_service/mod.rs"]
mod tests;

/// Classify a candidate project directory without a launcher service.
///
/// The check reads only `path` and the disk, so the snapshot query path can run
/// it with no editor session behind it. [`LauncherService::validate_project_path`]
/// is the same call.
pub fn validate_project_path(path: impl AsRef<Path>) -> RecentProjectStatus {
    let Ok(project_dir) = launcher_project_dir(path.as_ref()) else {
        return RecentProjectStatus::DirectoryMissing;
    };
    validate_recent_project_at_path(&project_dir)
}

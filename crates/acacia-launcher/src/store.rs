use std::fs;
use std::path::{Path, PathBuf};

use acacia_core::GraphicsBackendPreference;
use acacia_editor_protocol::startup::StartupFiles;
use acacia_paths::AcaciaPaths;
use serde::{Deserialize, Serialize};

#[cfg(target_os = "macos")]
use objc2_foundation::{NSFileManager, NSURL};

use crate::LauncherError;
use crate::config::{EditorSession, LauncherConfig, ProjectRecord};
use crate::project::{default_project_root, expand_user_path};
use crate::sessions::clean_inactive_sessions;

pub trait Trash {
    fn move_to_trash(&self, path: &Path) -> Result<(), LauncherError>;
}

pub struct SystemTrash;

impl Trash for SystemTrash {
    fn move_to_trash(&self, path: &Path) -> Result<(), LauncherError> {
        move_to_system_trash(path)
    }
}

fn move_to_system_trash(path: &Path) -> Result<(), LauncherError> {
    move_to_system_trash_platform(path)
}

#[cfg(target_os = "macos")]
fn move_to_system_trash_platform(path: &Path) -> Result<(), LauncherError> {
    let url = if path.is_dir() {
        NSURL::from_directory_path(path)
    } else {
        NSURL::from_file_path(path)
    }
    .ok_or_else(|| LauncherError::TrashFailed(format!("invalid path: {}", path.display())))?;
    let mut resulting_url = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut resulting_url))
        .map_err(|err| LauncherError::TrashFailed(format!("{err:?}")))
}

#[cfg(not(target_os = "macos"))]
fn move_to_system_trash_platform(path: &Path) -> Result<(), LauncherError> {
    trash::delete(path).map_err(|err| LauncherError::TrashFailed(err.to_string()))
}

#[derive(Debug, Clone)]
pub struct LauncherStore {
    paths: AcaciaPaths,
}

impl LauncherStore {
    pub fn discover() -> Result<Self, LauncherError> {
        Ok(Self {
            paths: AcaciaPaths::discover()?,
        })
    }

    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self {
            paths: AcaciaPaths::from_root(root.into()),
        }
    }

    pub fn paths(&self) -> &AcaciaPaths {
        &self.paths
    }

    pub fn settings_path(&self) -> PathBuf {
        self.paths.launcher_settings_file()
    }

    pub fn state_path(&self) -> PathBuf {
        self.paths.launcher_state_file()
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.paths.launcher_logs_dir()
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.paths.launcher_cache_dir()
    }

    /// Where an editor opening `project` reports its start, and holds the lock
    /// that says it runs.
    pub fn startup_files(&self, project: &Path) -> StartupFiles {
        StartupFiles::in_dir(self.paths.project_state_dir(project).join("startup"))
    }

    pub fn ensure_dirs(&self) -> Result<(), LauncherError> {
        fs::create_dir_all(self.paths.settings_dir())?;
        fs::create_dir_all(self.paths.state_dir())?;
        fs::create_dir_all(self.logs_dir())?;
        fs::create_dir_all(self.cache_dir())?;
        Ok(())
    }

    pub fn load_config(&self) -> Result<LauncherConfig, LauncherError> {
        self.ensure_dirs()?;
        let settings_path = self.settings_path();
        let state_path = self.state_path();
        let settings_exists = settings_path.exists();
        let state_exists = state_path.exists();
        let settings = if settings_exists {
            toml::from_str::<LauncherSettingsFile>(&fs::read_to_string(&settings_path)?)?
        } else {
            LauncherSettingsFile::default()
        };
        let state = if state_exists {
            toml::from_str::<LauncherStateFile>(&fs::read_to_string(&state_path)?)?
        } else {
            LauncherStateFile::default()
        };
        let mut config = LauncherConfig {
            project_root: settings.project_root,
            graphics_backend: settings.graphics_backend,
            known_projects: state.known_projects,
            recent_projects: state.recent_projects,
            active_sessions: state.active_sessions,
        };
        config.project_root = expand_user_path(&config.project_root)?;
        config.known_projects = normalize_records(std::mem::take(&mut config.known_projects))?;
        config.recent_projects = normalize_records(std::mem::take(&mut config.recent_projects))?;
        // Nothing watches an editor close, so the session it leaves behind is
        // dropped for good by the next launcher that reads the state.
        let pruned = clean_inactive_sessions(&mut config);
        if pruned || !settings_exists || !state_exists {
            self.save_config(&config)?;
        }
        Ok(config)
    }

    pub fn save_config(&self, config: &LauncherConfig) -> Result<(), LauncherError> {
        self.ensure_dirs()?;
        let settings = LauncherSettingsFile {
            project_root: config.project_root.clone(),
            graphics_backend: config.graphics_backend,
        };
        let state = LauncherStateFile {
            known_projects: config.known_projects.clone(),
            recent_projects: config.recent_projects.clone(),
            active_sessions: config.active_sessions.clone(),
        };
        fs::write(self.settings_path(), toml::to_string_pretty(&settings)?)?;
        fs::write(self.state_path(), toml::to_string_pretty(&state)?)?;
        Ok(())
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LauncherSettingsFile {
    project_root: PathBuf,
    #[serde(default)]
    graphics_backend: GraphicsBackendPreference,
}

impl Default for LauncherSettingsFile {
    fn default() -> Self {
        Self {
            project_root: default_project_root(),
            graphics_backend: GraphicsBackendPreference::default(),
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LauncherStateFile {
    known_projects: Vec<ProjectRecord>,
    recent_projects: Vec<ProjectRecord>,
    active_sessions: Vec<EditorSession>,
}

fn normalize_records(records: Vec<ProjectRecord>) -> Result<Vec<ProjectRecord>, LauncherError> {
    let expanded = records
        .into_iter()
        .map(|record| {
            Ok(ProjectRecord {
                path: expand_user_path(&record.path)?,
                last_opened_unix: record.last_opened_unix,
            })
        })
        .collect::<Result<Vec<_>, LauncherError>>()?;
    Ok(acacia_project::manifest::dedupe_preserving_order(
        expanded,
        None,
        |record| record.path.clone(),
    ))
}

#[cfg(test)]
#[path = "tests/store/mod.rs"]
mod tests;

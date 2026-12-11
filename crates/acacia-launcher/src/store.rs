use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use acacia_core::GraphicsBackendPreference;
use acacia_editor_protocol::startup::StartupFiles;
use acacia_paths::AcaciaPaths;
use serde::de::DeserializeOwned;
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

    /// Read the settings and the state. A file that cannot be read is set
    /// aside and its defaults are used, so one bad file never stops the
    /// launcher; only a data directory that cannot be made is an error.
    pub fn load_config(&self) -> Result<LoadedConfig, LauncherError> {
        self.ensure_dirs()?;
        let mut set_aside = Vec::new();
        let settings = read_or_set_aside::<LauncherSettingsFile>(&self.settings_path(), &mut set_aside)?;
        let state = read_or_set_aside::<LauncherStateFile>(&self.state_path(), &mut set_aside)?;
        let missing = settings.is_none() || state.is_none();
        let settings = settings.unwrap_or_default();
        let state = state.unwrap_or_default();
        let mut config = LauncherConfig {
            project_root: expand_user_path(&settings.project_root)?,
            graphics_backend: settings.graphics_backend,
            known_projects: normalize_records(state.known_projects)?,
            recent_projects: normalize_records(state.recent_projects)?,
            excluded_projects: normalize_paths(state.excluded_projects)?,
            active_sessions: state.active_sessions,
        };
        // Nothing watches an editor close, so the session it leaves behind is
        // dropped for good by the next launcher that reads the state.
        let pruned = clean_inactive_sessions(&mut config);
        if pruned || missing {
            self.save_config(&config)?;
        }
        Ok(LoadedConfig { config, set_aside })
    }

    /// Write the settings and the state. Each file is written beside itself
    /// and renamed over itself, so a reader, another launcher among them,
    /// sees the old file or the new one and never part of one.
    pub fn save_config(&self, config: &LauncherConfig) -> Result<(), LauncherError> {
        self.ensure_dirs()?;
        let settings = LauncherSettingsFile {
            project_root: config.project_root.clone(),
            graphics_backend: config.graphics_backend,
        };
        let state = LauncherStateFile {
            known_projects: config.known_projects.clone(),
            recent_projects: config.recent_projects.clone(),
            excluded_projects: config.excluded_projects.clone(),
            active_sessions: config.active_sessions.clone(),
        };
        write_atomically(&self.settings_path(), &toml::to_string_pretty(&settings)?)?;
        write_atomically(&self.state_path(), &toml::to_string_pretty(&state)?)?;
        Ok(())
    }
}

/// The settings and state the launcher starts with, and the files it had to
/// set aside to get them.
#[derive(Debug)]
pub struct LoadedConfig {
    pub config: LauncherConfig,
    pub set_aside: Vec<SetAside>,
}

/// A settings or state file the launcher could not read, and where it moved
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetAside {
    pub file: PathBuf,
    pub moved_to: PathBuf,
    pub error: String,
}

/// The file at `path`, `None` when there is none yet or when it could not be
/// read; that one is renamed aside with the time in its name and noted in
/// `set_aside`.
fn read_or_set_aside<T: DeserializeOwned>(
    path: &Path,
    set_aside: &mut Vec<SetAside>,
) -> Result<Option<T>, LauncherError> {
    let error = match fs::read_to_string(path) {
        Ok(text) => match toml::from_str(&text) {
            Ok(file) => return Ok(Some(file)),
            Err(error) => error.to_string(),
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => error.to_string(),
    };
    let mut moved_to = path.as_os_str().to_owned();
    moved_to.push(format!(".unreadable-{}", utc_stamp(now_unix())));
    let moved_to = PathBuf::from(moved_to);
    fs::rename(path, &moved_to)?;
    set_aside.push(SetAside {
        file: path.to_owned(),
        moved_to,
        error,
    });
    Ok(None)
}

/// Write `text` to a file of this process beside `path`, then rename it over
/// `path`. Two launchers saving at once each rename a whole file, and the
/// last one wins.
fn write_atomically(path: &Path, text: &str) -> io::Result<()> {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(format!(".{}.tmp", std::process::id()));
    let temporary = PathBuf::from(temporary);
    fs::write(&temporary, text)?;
    fs::rename(&temporary, path)
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// `unix_seconds` as a UTC `yyyymmdd-hhmmss`.
fn utc_stamp(unix_seconds: u64) -> String {
    let (days, seconds) = (unix_seconds / 86_400, unix_seconds % 86_400);
    // Howard Hinnant's civil_from_days, for days since 1970-01-01.
    let shifted = days + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted % 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    excluded_projects: Vec<PathBuf>,
    active_sessions: Vec<EditorSession>,
}

fn normalize_paths(paths: Vec<PathBuf>) -> Result<Vec<PathBuf>, LauncherError> {
    let expanded = paths
        .into_iter()
        .map(|path| expand_user_path(&path))
        .collect::<Result<Vec<_>, LauncherError>>()?;
    Ok(acacia_project::manifest::dedupe_preserving_order(
        expanded,
        None,
        |path| path.clone(),
    ))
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

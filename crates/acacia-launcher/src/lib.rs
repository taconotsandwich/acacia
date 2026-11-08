#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use acacia_engine_packages::{
    EDITOR_BUILD_MANIFEST_FILE, EditorPackageBuildManifest, EditorPackageBuildManifestV1ParseError,
    EnginePackageDomain, EnginePackageKind, catalog, enabled_platform_build_targets,
    parse_editor_package_build_manifest_v1, resolve_engine_packages,
};
use acacia_paths::AcaciaPaths;
use acacia_project::manifest::{ManifestError, ProjectManifest};
use acacia_project::scaffold::{PackageScaffoldOptions, ScaffoldOptions};
use serde::{Deserialize, Serialize};

#[cfg(target_os = "macos")]
use objc2_foundation::{NSFileManager, NSURL};

#[derive(Debug, thiserror::Error)]
pub enum LauncherError {
    #[error("no project selected")]
    NoProjectSelected,
    #[error("no project is listed at {0}")]
    ProjectNotListed(String),
    #[error("this removal action is unavailable for the project")]
    ProjectRemovalUnavailable,

    #[error("user home directory is unavailable")]
    MissingUserHome,

    #[error(transparent)]
    Paths(#[from] acacia_paths::AcaciaPathError),

    #[error("project root must not be empty")]
    EmptyProjectRoot,

    #[error(transparent)]
    InvalidProjectName(#[from] acacia_project::manifest::InvalidProjectName),

    #[error("project already exists at {0}")]
    ProjectAlreadyExists(String),

    #[error("project does not exist at {0}")]
    ProjectNotFound(String),

    #[error("project at {path} is open in editor process {pid}")]
    ProjectInUse { path: String, pid: u32 },

    #[error("editor executable was not found next to the launcher: {0}")]
    EditorNotFound(String),

    #[error("failed to read editor package manifest {path}: {source}")]
    EditorPackageManifestRead {
        path: String,
        source: std::io::Error,
    },

    #[error("failed to parse editor package manifest {path}: {source}")]
    EditorPackageManifestParse {
        path: String,
        source: EditorPackageBuildManifestV1ParseError,
    },

    #[error("project requires packages unsupported by this editor build ({mode}): {missing}")]
    UnsupportedEditorPackages { mode: String, missing: String },

    #[error("failed to read/write launcher config: {0}")]
    ConfigIo(#[from] std::io::Error),

    #[error("failed to parse launcher config: {0}")]
    ConfigDeserialize(#[from] toml::de::Error),

    #[error("failed to serialize launcher config: {0}")]
    ConfigSerialize(#[from] toml::ser::Error),

    #[error("failed to create project: {0}")]
    ProjectCreate(String),

    #[error("failed to load project manifest: {0}")]
    Manifest(#[from] ManifestError),

    #[error("{0}")]
    EnginePackages(#[from] acacia_engine_packages::EnginePackageError),

    #[error("failed to move project to OS Trash: {0}")]
    TrashFailed(String),

    #[error("failed to reveal project: {0}")]
    RevealFailed(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectRecord {
    pub path: PathBuf,
    #[serde(default)]
    pub last_opened_unix: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorSession {
    pub project_path: PathBuf,
    pub pid: u32,
}

/// The graphics backend the launcher starts the editor on.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphicsBackend {
    /// Metal on macOS, Vulkan elsewhere.
    #[default]
    Native,
    Wgpu,
}

impl GraphicsBackend {
    pub const ALL: [Self; 2] = [Self::Native, Self::Wgpu];

    /// How the settings file and the editor's `ACACIA_GRAPHICS_BACKEND` spell
    /// this backend.
    pub fn name(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Wgpu => "wgpu",
        }
    }

    /// What the launcher calls this backend on the platform it runs on.
    pub fn label(self) -> &'static str {
        match self {
            Self::Native if cfg!(target_os = "macos") => "Metal",
            Self::Native => "Vulkan",
            Self::Wgpu => "wgpu",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LauncherConfig {
    pub project_root: PathBuf,
    pub graphics_backend: GraphicsBackend,
    pub known_projects: Vec<ProjectRecord>,
    pub recent_projects: Vec<ProjectRecord>,
    pub active_sessions: Vec<EditorSession>,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            project_root: default_project_root(),
            graphics_backend: GraphicsBackend::default(),
            known_projects: Vec::new(),
            recent_projects: Vec::new(),
            active_sessions: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectInfo {
    pub name: String,
    pub path: PathBuf,
    pub valid: bool,
    pub external: bool,
    /// The project's folder is gone from disk. Distinct from `!valid`, which
    /// also covers a folder that exists but has an unreadable/unsupported
    /// manifest. Drives whether the launcher offers "Remove from List"
    /// (a missing folder can never be moved to Trash, so it would otherwise be
    /// stuck in the list forever).
    pub missing: bool,
    pub status: String,
    pub requested_engine_packages: Vec<String>,
    pub engine_packages: Vec<String>,
    pub platform_targets: Vec<String>,
    pub last_opened_unix: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectPackageInfo {
    pub id: String,
    pub display_name: String,
    pub description: String,
    pub domain: String,
    pub supported: bool,
    pub requested: bool,
    pub enabled: bool,
    pub editable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorLaunchPlan {
    pub executable: PathBuf,
    pub project_path: PathBuf,
    pub log_path: PathBuf,
}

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
        let pruned = lifecycle::clean_inactive_sessions(&mut config);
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
    graphics_backend: GraphicsBackend,
}

impl Default for LauncherSettingsFile {
    fn default() -> Self {
        Self {
            project_root: default_project_root(),
            graphics_backend: GraphicsBackend::default(),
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
    let mut seen = BTreeSet::new();
    let mut normalized = Vec::new();
    for record in records {
        let path = expand_user_path(&record.path)?;
        if seen.insert(path.clone()) {
            normalized.push(ProjectRecord {
                path,
                last_opened_unix: record.last_opened_unix,
            });
        }
    }
    Ok(normalized)
}

mod launch;
mod lifecycle;
pub mod presentation;
mod project;

pub use launch::{
    EDITOR_STARTUP_TIMEOUT, EditorLaunch, EditorStartup, current_editor_package_manifest,
    launch_plan, launch_project, load_editor_package_manifest_for_executable,
    resolve_editor_executable,
};
pub use lifecycle::{active_session_pid, delete_project, reveal_project, unregister_project};
pub use project::{
    create_project, create_project_from_template, create_project_with_git, default_project_root,
    default_template_id, expand_user_path, package_options_for_selection,
    package_options_for_selection_with_editor_manifest, packages_for_template, register_project,
    scan_projects, scan_projects_with_editor_manifest, set_project_root, slug_from_project_name,
    template_presets,
};

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

use std::path::PathBuf;

use acacia_core::GraphicsBackendPreference;
use serde::{Deserialize, Serialize};

use crate::LauncherError;
use crate::project::{default_package_root, default_project_root};
use crate::store::LauncherStore;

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

/// What the launcher calls a backend preference on the platform it runs on.
pub const fn graphics_backend_label(backend: GraphicsBackendPreference) -> &'static str {
    match backend {
        GraphicsBackendPreference::Native if cfg!(target_os = "macos") => "Metal",
        GraphicsBackendPreference::Native => "Vulkan",
        GraphicsBackendPreference::Wgpu => "wgpu",
    }
}

/// Start every editor on `backend` from here on.
pub fn set_graphics_backend(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    backend: GraphicsBackendPreference,
) -> Result<(), LauncherError> {
    store.reload(config)?;
    config.graphics_backend = backend;
    store.save_config(config)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LauncherConfig {
    pub project_root: PathBuf,
    /// The folder new packages go in when their creation names no other.
    pub package_root: PathBuf,
    pub graphics_backend: GraphicsBackendPreference,
    pub known_projects: Vec<ProjectRecord>,
    pub recent_projects: Vec<ProjectRecord>,
    #[serde(default)]
    pub excluded_projects: Vec<PathBuf>,
    pub active_sessions: Vec<EditorSession>,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            project_root: default_project_root(),
            package_root: default_package_root(),
            graphics_backend: GraphicsBackendPreference::default(),
            known_projects: Vec::new(),
            recent_projects: Vec::new(),
            excluded_projects: Vec::new(),
            active_sessions: Vec::new(),
        }
    }
}

//! Recent-project bookkeeping for the editor launcher.
//!
//! [`launcher_service::LauncherService`] is the single entrypoint for opening,
//! creating, and registering projects and for tracking the recent-projects
//! list that backs them; `storage` owns the on-disk TOML persistence,
//! normalization, and runtime path resolution underneath it.

use serde::{Deserialize, Serialize};

const MAX_RECENTS: usize = 12;

#[path = "recent/launcher_service.rs"]
mod launcher_service;
#[path = "recent/storage.rs"]
mod storage;

pub use launcher_service::{
    validate_project_path, LauncherProjectAction, LauncherProjectResult, LauncherService,
    LauncherServiceError, RecentProjectStatus,
};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RecentProjectEntry {
    pub name: String,
    pub path: String,
}

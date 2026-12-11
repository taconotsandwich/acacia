use std::path::Path;

use crate::LauncherError;
use crate::config::LauncherConfig;
use crate::project::expand_user_path;
use crate::store::{LauncherStore, Trash};

pub fn delete_project<T: Trash>(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    path: impl AsRef<Path>,
    trash: &T,
) -> Result<(), LauncherError> {
    let path = expand_user_path(path.as_ref())?;
    clean_inactive_sessions(config);
    if editor_running(store, config, &path)? {
        return Err(LauncherError::ProjectInUse(path.display().to_string()));
    }
    if !path.exists() {
        return Err(LauncherError::ProjectNotFound(path.display().to_string()));
    }
    trash.move_to_trash(&path)?;
    remove_project_records(config, &path);
    store.save_config(config)
}

/// Drop a project from the launcher's known/recent lists without touching its
/// filesystem folder. When the project lives inside `config.project_root`, its
/// path is persisted in `config.excluded_projects` so discovery skips it across
/// rescans and restarts until it is imported again.
pub fn unregister_project(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    path: impl AsRef<Path>,
) -> Result<(), LauncherError> {
    let path = expand_user_path(path.as_ref())?;
    clean_inactive_sessions(config);
    if editor_running(store, config, &path)? {
        return Err(LauncherError::ProjectInUse(path.display().to_string()));
    }
    remove_project_records(config, &path);
    if path.starts_with(&config.project_root) {
        config.excluded_projects.push(path);
    }
    store.save_config(config)
}

/// Whether an editor has the project at `path` open: a session a launcher
/// started still runs, or an editor holds the project's startup lock. The
/// lock also finds the editors whose session is not on record, such as one
/// whose session another launcher wrote over when it saved, or one started
/// while the state file was set aside.
pub fn editor_running(store: &LauncherStore, config: &LauncherConfig, path: &Path) -> Result<bool, LauncherError> {
    if config
        .active_sessions
        .iter()
        .any(|session| session.project_path == path && process_is_running(session.pid))
    {
        return Ok(true);
    }
    let files = store.startup_files(path);
    files.editor_running().map_err(|source| LauncherError::StartupDir {
        path: files.dir().display().to_string(),
        source,
    })
}

fn remove_project_records(config: &mut LauncherConfig, path: &Path) {
    config.known_projects.retain(|record| record.path != path);
    config.recent_projects.retain(|record| record.path != path);
    config.excluded_projects.retain(|excluded| excluded != path);
    config.active_sessions.retain(|session| session.project_path != path);
}

/// Drop the sessions whose editor has exited, and say whether there were any.
pub(crate) fn clean_inactive_sessions(config: &mut LauncherConfig) -> bool {
    let before = config.active_sessions.len();
    config.active_sessions.retain(|session| process_is_running(session.pid));
    config.active_sessions.len() != before
}

pub(crate) fn process_is_running(pid: u32) -> bool {
    acacia_process_supervisor::process_is_running(pid).unwrap_or(true)
}

#[cfg(test)]
#[path = "tests/sessions/mod.rs"]
mod tests;

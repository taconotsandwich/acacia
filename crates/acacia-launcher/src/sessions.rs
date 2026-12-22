use std::path::Path;

use acacia_editor_protocol::editor_lock::find_editor;

use crate::LauncherError;
use crate::config::LauncherConfig;
use crate::project::{listed_path, project_folder};
use crate::store::{LauncherStore, Trash};

pub fn delete_project<T: Trash>(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    path: impl AsRef<Path>,
    trash: &T,
) -> Result<(), LauncherError> {
    store.reload(config)?;
    let path = listed_path(config, project_folder(path.as_ref())?);
    if editor_running(config, &path)? {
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
    store.reload(config)?;
    let path = listed_path(config, project_folder(path.as_ref())?);
    if editor_running(config, &path)? {
        return Err(LauncherError::ProjectInUse(path.display().to_string()));
    }
    remove_project_records(config, &path);
    if path.starts_with(&config.project_root) {
        config.excluded_projects.push(path);
    }
    store.save_config(config)
}

/// Whether an editor has the project at `path` open: a session a launcher
/// started still runs, or an editor, windowed or headless, holds the project's
/// lock. The session finds an editor that has not taken the lock yet; the lock
/// finds every editor no session is on record for, such as one no launcher
/// started.
pub fn editor_running(config: &LauncherConfig, path: &Path) -> Result<bool, LauncherError> {
    if config
        .active_sessions
        .iter()
        .any(|session| session.project_path == path && process_is_running(session.pid))
    {
        return Ok(true);
    }
    let editor = find_editor(path).map_err(|source| LauncherError::EditorLock {
        path: path.display().to_string(),
        source,
    })?;
    Ok(editor.is_some())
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

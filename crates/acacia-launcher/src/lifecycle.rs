use super::*;

pub fn delete_project<T: Trash>(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    path: impl AsRef<Path>,
    trash: &T,
) -> Result<(), LauncherError> {
    let path = expand_user_path(path.as_ref())?;
    clean_inactive_sessions(config);
    if let Some(session) = config
        .active_sessions
        .iter()
        .find(|session| session.project_path == path && process_is_running(session.pid))
    {
        return Err(LauncherError::ProjectInUse {
            path: path.display().to_string(),
            pid: session.pid,
        });
    }
    if !path.exists() {
        return Err(LauncherError::ProjectNotFound(path.display().to_string()));
    }
    trash.move_to_trash(&path)?;
    remove_project_records(config, &path);
    store.save_config(config)
}

/// Drop a project from the launcher's known/recent lists without touching its
/// filesystem folder. Unlike `delete_project`, this never moves anything to
/// Trash: it exists for externally-registered projects, where "remove from
/// the launcher" and "delete the folder" are two different user intents that
/// the launcher previously conflated into a single always-Trash action.
pub fn unregister_project(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    path: impl AsRef<Path>,
) -> Result<(), LauncherError> {
    let path = expand_user_path(path.as_ref())?;
    clean_inactive_sessions(config);
    if let Some(session) = config
        .active_sessions
        .iter()
        .find(|session| session.project_path == path && process_is_running(session.pid))
    {
        return Err(LauncherError::ProjectInUse {
            path: path.display().to_string(),
            pid: session.pid,
        });
    }
    remove_project_records(config, &path);
    store.save_config(config)
}

/// The pid of a still-running editor session for `path`, if the launcher has
/// one on record; prunes any session whose process has already exited first.
/// Used by the resident launcher (L9) to avoid spawning a second editor
/// process against a project that is already open, instead of the previous
/// one-shot "quit after first Open Editor" behavior.
pub fn active_session_pid(config: &mut LauncherConfig, path: &Path) -> Option<u32> {
    clean_inactive_sessions(config);
    config
        .active_sessions
        .iter()
        .find(|session| session.project_path == path)
        .map(|session| session.pid)
}

pub fn reveal_project(path: impl AsRef<Path>) -> Result<(), LauncherError> {
    opener::reveal(path.as_ref()).map_err(|err| LauncherError::RevealFailed(err.to_string()))
}

fn remove_project_records(config: &mut LauncherConfig, path: &Path) {
    config.known_projects.retain(|record| record.path != path);
    config.recent_projects.retain(|record| record.path != path);
    config
        .active_sessions
        .retain(|session| session.project_path != path);
}

/// Drop the sessions whose editor has exited, and say whether there were any.
pub(super) fn clean_inactive_sessions(config: &mut LauncherConfig) -> bool {
    let before = config.active_sessions.len();
    config
        .active_sessions
        .retain(|session| process_is_running(session.pid));
    config.active_sessions.len() != before
}

#[cfg(unix)]
fn process_is_running(pid: u32) -> bool {
    Command::new("kill")
        .arg("-0")
        .arg(pid.to_string())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn process_is_running(_pid: u32) -> bool {
    false
}

pub(super) fn sanitize_filename(path: &Path) -> String {
    path.to_string_lossy()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '-'
            }
        })
        .collect()
}

pub(super) fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

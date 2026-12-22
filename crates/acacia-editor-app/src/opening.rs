use std::ffi::OsString;
use std::path::{Path, PathBuf};

use acacia_editor_host::startup::paths;
use acacia_editor_protocol::editor_lock::{EditorLockError, EditorPresence, HostMode};
use acacia_project::manifest::normalize_project_dir_input;

use crate::arguments::{ControlSocket, EditorArgsError, EditorArguments};

/// What the command line asks this editor to open, with the editor lock of the
/// project held.
#[derive(Debug)]
pub struct Opening {
    pub project: PathBuf,
    pub serve: Option<ControlSocket>,
    pub presence: EditorPresence,
}

#[derive(Debug)]
pub enum OpeningError {
    Arguments(EditorArgsError),
    EditorLock(EditorLockError),
}

impl std::fmt::Display for OpeningError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Arguments(source) => write!(f, "{source}"),
            Self::EditorLock(source) => write!(f, "{source}"),
        }
    }
}

impl std::error::Error for OpeningError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Arguments(source) => Some(source),
            Self::EditorLock(source) => Some(source),
        }
    }
}

impl Opening {
    pub fn from_args(args: impl IntoIterator<Item = OsString>) -> Result<Self, OpeningError> {
        let arguments = EditorArguments::parse(args).map_err(OpeningError::Arguments)?;
        let project =
            paths::startup_project_path_from(arguments.project, std::env::var_os("ACACIA_EDITOR_PROJECT"), || {
                paths::resolve_default_project_path_from_executable(
                    std::env::current_exe().ok().as_deref(),
                    &acacia_paths::engine_source_root().join("samples/sample-3d-minimal"),
                )
            });
        Ok(Self {
            presence: take_project(&project).map_err(OpeningError::EditorLock)?,
            project,
            serve: arguments.serve,
        })
    }
}

/// Take the editor lock of `project`. A path that names no project has none to
/// take, and opening it says why.
fn take_project(project: &Path) -> Result<EditorPresence, EditorLockError> {
    match normalize_project_dir_input(project) {
        Ok(project_dir) if project_dir.join("acacia.toml").is_file() => {
            EditorPresence::open(&project_dir, HostMode::Live)
        }
        _ => Ok(EditorPresence::new(HostMode::Live)),
    }
}

#[cfg(test)]
#[path = "tests/opening/mod.rs"]
mod tests;

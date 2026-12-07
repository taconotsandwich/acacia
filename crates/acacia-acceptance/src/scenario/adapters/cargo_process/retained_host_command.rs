use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

use crate::executable_artifact::ExecutableFileIdentity;

/// A host tool that scenario Cargo builds run, found on the host PATH when the
/// adapter installs and revalidated before every command.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct RetainedHostCommand {
    name: &'static str,
    command_path: PathBuf,
    command_directory: PathBuf,
    executable: ExecutableFileIdentity,
    path_command: PathBuf,
}

impl RetainedHostCommand {
    /// The first `name` executable on `path`, or `None` when no entry holds one.
    pub(super) fn find(name: &str, path: &OsStr) -> Result<Option<PathBuf>, String> {
        let current_directory =
            std::env::current_dir().map_err(|error| format!("resolve host PATH for retained {name}: {error}"))?;
        for directory in std::env::split_paths(path) {
            let directory = if directory.is_absolute() {
                directory
            } else {
                current_directory.join(directory)
            };
            let candidate = directory.join(file_name(name));
            if candidate.is_file() {
                return Ok(Some(candidate));
            }
        }
        Ok(None)
    }

    pub(super) fn capture(name: &'static str, command_path: PathBuf) -> Result<Self, String> {
        let command_directory = command_path
            .parent()
            .ok_or_else(|| {
                format!(
                    "retained {name} command `{}` has no parent directory",
                    command_path.display()
                )
            })?
            .canonicalize()
            .map_err(|error| {
                format!(
                    "canonicalize retained {name} command directory for `{}`: {error}",
                    command_path.display()
                )
            })?;
        let command_file = command_path
            .file_name()
            .filter(|file| !file.is_empty())
            .map(std::ffi::OsStr::to_os_string)
            .unwrap_or_else(|| OsString::from(file_name(name)));
        let path_command = command_directory.join(command_file);
        let command_path = path_command.canonicalize().map_err(|error| {
            format!(
                "canonicalize retained {name} command `{}`: {error}",
                path_command.display()
            )
        })?;
        let executable = ExecutableFileIdentity::capture(command_path.clone())
            .map_err(|error| format!("capture retained {name} command: {error}"))?;
        Ok(Self {
            name,
            command_path,
            command_directory,
            executable,
            path_command,
        })
    }

    pub(super) fn validate_unchanged(&self) -> Result<(), String> {
        let name = self.name;
        let observed_path = self.path_command.canonicalize().map_err(|error| {
            format!(
                "validate retained {name} PATH command `{}`: {error}",
                self.path_command.display()
            )
        })?;
        if observed_path != self.command_path {
            return Err(format!(
                "retained {name} PATH command `{}` changed from `{}` to `{}`",
                self.path_command.display(),
                self.command_path.display(),
                observed_path.display()
            ));
        }
        self.executable
            .validate_unchanged()
            .map_err(|error| format!("validate retained {name} command: {error}"))
    }

    pub(super) fn command_path(&self) -> &Path {
        &self.command_path
    }

    pub(super) fn command_directory(&self) -> &Path {
        &self.command_directory
    }
}

fn file_name(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

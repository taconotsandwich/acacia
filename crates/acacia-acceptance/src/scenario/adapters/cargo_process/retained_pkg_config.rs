use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
};

use crate::executable_artifact::ExecutableFileIdentity;

const SEARCH_ENVIRONMENT: [&str; 3] = [
    "PKG_CONFIG_PATH",
    "PKG_CONFIG_LIBDIR",
    "PKG_CONFIG_SYSROOT_DIR",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct RetainedPkgConfig {
    command_path: PathBuf,
    command_directory: PathBuf,
    executable: ExecutableFileIdentity,
    path_command: PathBuf,
    search_environment: [Option<OsString>; SEARCH_ENVIRONMENT.len()],
}

impl RetainedPkgConfig {
    pub(super) fn capture() -> Result<Self, String> {
        let path = std::env::var_os("PATH").ok_or_else(|| {
            "retained Cargo pkg-config unavailable: host PATH is unset".to_owned()
        })?;
        let command_path = find_pkg_config(&path)?.ok_or_else(|| {
            "retained Cargo pkg-config unavailable: `pkg-config` was not found on host PATH"
                .to_owned()
        })?;
        let search_environment = SEARCH_ENVIRONMENT.map(std::env::var_os);
        Self::capture_with_environment(command_path, search_environment)
    }

    #[cfg(test)]
    pub(super) fn capture_for_test(command_path: PathBuf) -> Result<Self, String> {
        Self::capture_with_environment(command_path, [None, None, None])
    }

    fn capture_with_environment(
        command_path: PathBuf,
        search_environment: [Option<OsString>; SEARCH_ENVIRONMENT.len()],
    ) -> Result<Self, String> {
        let command_directory = command_path
            .parent()
            .ok_or_else(|| {
                format!(
                    "retained pkg-config command `{}` has no parent directory",
                    command_path.display()
                )
            })?
            .canonicalize()
            .map_err(|error| {
                format!(
                    "canonicalize retained pkg-config command directory for `{}`: {error}",
                    command_path.display()
                )
            })?;
        let path_command = command_directory.join(pkg_config_file_name());
        let command_path = path_command.canonicalize().map_err(|error| {
            format!(
                "canonicalize retained pkg-config command `{}`: {error}",
                path_command.display()
            )
        })?;
        let executable = ExecutableFileIdentity::capture(command_path.clone())
            .map_err(|error| format!("capture retained pkg-config command: {error}"))?;
        Ok(Self {
            command_path,
            command_directory,
            executable,
            path_command,
            search_environment,
        })
    }

    pub(super) fn validate_unchanged(&self) -> Result<(), String> {
        let observed_path = self.path_command.canonicalize().map_err(|error| {
            format!(
                "validate retained pkg-config PATH command `{}`: {error}",
                self.path_command.display()
            )
        })?;
        if observed_path != self.command_path {
            return Err(format!(
                "retained pkg-config PATH command `{}` changed from `{}` to `{}`",
                self.path_command.display(),
                self.command_path.display(),
                observed_path.display()
            ));
        }
        self.executable
            .validate_unchanged()
            .map_err(|error| format!("validate retained pkg-config command: {error}"))
    }

    pub(super) fn command_path(&self) -> &Path {
        &self.command_path
    }

    pub(super) fn command_directory(&self) -> &Path {
        &self.command_directory
    }

    pub(super) fn configure(&self, command: &mut Command) {
        command.env("PKG_CONFIG", &self.command_path);
        for (name, value) in SEARCH_ENVIRONMENT
            .into_iter()
            .zip(self.search_environment.iter())
        {
            if let Some(value) = value {
                command.env(name, value);
            }
        }
    }
}

fn find_pkg_config(path: &std::ffi::OsStr) -> Result<Option<PathBuf>, String> {
    let current_directory = std::env::current_dir()
        .map_err(|error| format!("resolve host PATH for retained pkg-config: {error}"))?;
    for directory in std::env::split_paths(path) {
        let directory = if directory.is_absolute() {
            directory
        } else {
            current_directory.join(directory)
        };
        let candidate = directory.join(pkg_config_file_name());
        if candidate.is_file() {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

fn pkg_config_file_name() -> String {
    format!("pkg-config{}", std::env::consts::EXE_SUFFIX)
}

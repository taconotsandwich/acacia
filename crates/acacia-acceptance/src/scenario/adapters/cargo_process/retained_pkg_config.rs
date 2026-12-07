use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
};

use super::retained_host_command::RetainedHostCommand;

const HOST_TARGET: &str = env!("ACACIA_ACCEPTANCE_HOST_TARGET");
const PKG_CONFIG: &str = "pkg-config";
const SEARCH_ENVIRONMENT: [&str; 3] = ["PKG_CONFIG_PATH", "PKG_CONFIG_LIBDIR", "PKG_CONFIG_SYSROOT_DIR"];

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct RetainedPkgConfig {
    command: RetainedHostCommand,
    target_command: Option<(String, RetainedHostCommand)>,
    search_environment: [Option<OsString>; SEARCH_ENVIRONMENT.len()],
}

impl RetainedPkgConfig {
    pub(super) fn capture() -> Result<Self, String> {
        Self::capture_from(&|name| std::env::var_os(name))
    }

    pub(super) fn capture_from(lookup: &dyn Fn(&str) -> Option<OsString>) -> Result<Self, String> {
        let path =
            lookup("PATH").ok_or_else(|| "retained Cargo pkg-config unavailable: host PATH is unset".to_owned())?;
        let command_path = match lookup("PKG_CONFIG").filter(|value| !value.is_empty()) {
            Some(configured) => resolve_configured_pkg_config("PKG_CONFIG", &configured, &path)?,
            None => RetainedHostCommand::find(PKG_CONFIG, &path)?.ok_or_else(|| {
                "retained Cargo pkg-config unavailable: `pkg-config` was not found on host PATH".to_owned()
            })?,
        };
        let target_command = match lookup_target_override(lookup, "PKG_CONFIG") {
            Some((variable, configured)) => {
                let target_path = resolve_configured_pkg_config(&variable, &configured, &path)?;
                Some((variable, RetainedHostCommand::capture(PKG_CONFIG, target_path)?))
            }
            None => None,
        };
        let search_environment = SEARCH_ENVIRONMENT.map(|name| lookup_targeted(lookup, name));
        Self::capture_with_environment(command_path, target_command, search_environment)
    }

    #[cfg(test)]
    pub(super) fn capture_for_test(command_path: PathBuf) -> Result<Self, String> {
        Self::capture_with_environment(command_path, None, [None, None, None])
    }

    fn capture_with_environment(
        command_path: PathBuf,
        target_command: Option<(String, RetainedHostCommand)>,
        search_environment: [Option<OsString>; SEARCH_ENVIRONMENT.len()],
    ) -> Result<Self, String> {
        Ok(Self {
            command: RetainedHostCommand::capture(PKG_CONFIG, command_path)?,
            target_command,
            search_environment,
        })
    }

    pub(super) fn validate_unchanged(&self) -> Result<(), String> {
        self.command.validate_unchanged()?;
        if let Some((_, target_command)) = &self.target_command {
            target_command.validate_unchanged()?;
        }
        Ok(())
    }

    pub(super) fn command_path(&self) -> &Path {
        self.command.command_path()
    }

    pub(super) fn command_directory(&self) -> &Path {
        self.command.command_directory()
    }

    pub(super) fn configure(&self, command: &mut Command) {
        command.env("PKG_CONFIG", self.command_path());
        if let Some((variable, target_command)) = &self.target_command {
            command.env(variable, target_command.command_path());
        }
        for (name, value) in SEARCH_ENVIRONMENT.into_iter().zip(self.search_environment.iter()) {
            if let Some(value) = value {
                command.env(name, value);
            }
        }
    }
}

/// Resolves a pkg-config target or host override for the host target in the
/// `pkg-config` crate's precedence order before the plain variable:
/// `<var>_<target>`, `<var>_<target_u>`, then `HOST_<var>`.
fn lookup_target_override(lookup: &dyn Fn(&str) -> Option<OsString>, base: &str) -> Option<(String, OsString)> {
    let target_underscored = HOST_TARGET.replace('-', "_");
    let candidates = [
        format!("{base}_{HOST_TARGET}"),
        format!("{base}_{target_underscored}"),
        format!("HOST_{base}"),
    ];
    for name in candidates {
        if let Some(value) = lookup(&name).filter(|value| !value.is_empty()) {
            return Some((name, value));
        }
    }
    None
}

fn lookup_targeted(lookup: &dyn Fn(&str) -> Option<OsString>, base: &str) -> Option<OsString> {
    lookup_target_override(lookup, base)
        .map(|(_, value)| value)
        .or_else(|| lookup(base).filter(|value| !value.is_empty()))
}

fn resolve_configured_pkg_config(
    variable: &str,
    configured: &std::ffi::OsStr,
    path: &std::ffi::OsStr,
) -> Result<PathBuf, String> {
    let candidate = Path::new(configured);
    if candidate.components().count() > 1 || candidate.is_absolute() {
        return Ok(candidate.to_path_buf());
    }
    let name = candidate.to_str().ok_or_else(|| {
        format!(
            "retained Cargo pkg-config unavailable: configured {variable} `{}` is not valid UTF-8",
            candidate.display()
        )
    })?;
    RetainedHostCommand::find(name, path)?
        .ok_or_else(|| format!("retained Cargo pkg-config unavailable: configured `{name}` was not found on host PATH"))
}

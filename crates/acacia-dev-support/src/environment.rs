use std::{
    env,
    ffi::{OsStr, OsString},
    fmt,
    path::Path,
    process::{self, Command},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EnvVarError {
    InvalidPositiveUsize { name: String, value: OsString },
}

impl fmt::Display for EnvVarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPositiveUsize { name, value } => {
                write!(f, "{name} must be a positive integer, got {value:?}")
            }
        }
    }
}

impl std::error::Error for EnvVarError {}

pub fn positive_env_usize(name: &str, value: Option<&OsStr>, default: usize) -> Result<usize, EnvVarError> {
    let Some(value) = value else {
        return Ok(default);
    };
    value
        .to_str()
        .filter(|value| !value.starts_with('0') && value.bytes().all(|byte| byte.is_ascii_digit()))
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| EnvVarError::InvalidPositiveUsize {
            name: name.to_owned(),
            value: value.to_os_string(),
        })
}

/// `cargo run` hands a binary its own package environment, `CARGO` and
/// `OUT_DIR`, and every child cargo would inherit them. Build scripts that
/// watch those names, such as ring's, would then
/// rerun and rebuild their dependents. Call this first in `main`: when any of
/// those names is set, the binary runs itself again without them, with the
/// same arguments, and never returns. The process environment is never
/// changed in place.
///
/// On Unix the binary replaces itself, so the process id stays the same. On
/// Windows, which has no `exec`, it waits for the second run and exits with
/// its status.
pub fn drop_cargo_run_environment() {
    let names = cargo_run_variables(env::vars_os().map(|(name, _)| name));
    if names.is_empty() {
        return;
    }
    let executable = match env::current_exe() {
        Ok(executable) => executable,
        Err(error) => fail(format!("could not locate the running binary: {error}")),
    };
    let mut command = relaunch(&executable, env::args_os().skip(1), &names);
    run_in_place(&mut command);
}

/// The names in `names` that `cargo run` sets for the binary's package.
fn cargo_run_variables(names: impl Iterator<Item = OsString>) -> Vec<OsString> {
    names
        .filter(|name| name.to_str().is_some_and(is_cargo_package_variable))
        .collect()
}

/// This binary again, with the same arguments and without `names`.
fn relaunch(executable: &Path, arguments: impl Iterator<Item = OsString>, names: &[OsString]) -> Command {
    let mut command = Command::new(executable);
    command.args(arguments);
    #[cfg(unix)]
    if let Some(name) = env::args_os().next() {
        std::os::unix::process::CommandExt::arg0(&mut command, name);
    }
    for name in names {
        command.env_remove(name);
    }
    command
}

#[cfg(unix)]
fn run_in_place(command: &mut Command) -> ! {
    let error = std::os::unix::process::CommandExt::exec(command);
    fail(format!(
        "could not run the binary again without the cargo run environment: {error}"
    ))
}

#[cfg(not(unix))]
fn run_in_place(command: &mut Command) -> ! {
    match command.status() {
        Ok(status) => process::exit(status.code().unwrap_or(1)),
        Err(error) => fail(format!(
            "could not run the binary again without the cargo run environment: {error}"
        )),
    }
}

fn fail(message: String) -> ! {
    eprintln!("just task: {message}");
    process::exit(1)
}

/// Without `CARGO`, child builds run `cargo` from PATH, and the rustup proxy
/// there resolves the same toolchain from the inherited `RUSTUP_TOOLCHAIN`.
fn is_cargo_package_variable(name: &str) -> bool {
    name.starts_with("CARGO_PKG_")
        || matches!(
            name,
            "CARGO" | "OUT_DIR" | "CARGO_MANIFEST_DIR" | "CARGO_MANIFEST_PATH" | "CARGO_MANIFEST_LINKS"
        )
}

#[cfg(test)]
#[path = "tests/environment.rs"]
mod tests;

use std::{
    ffi::{OsStr, OsString},
    fmt, format, fs, io,
    path::{Path, PathBuf},
    process::Command,
    string::String,
    vec::Vec,
};

/// Why reading or applying the engine's `rust-toolchain.toml` pin failed.
#[derive(Debug)]
pub enum ToolchainError {
    ReadPin { path: PathBuf, source: io::Error },
    ParsePin { path: PathBuf, source: toml::de::Error },
    MissingChannel { path: PathBuf },
}

impl fmt::Display for ToolchainError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadPin { path, source } => write!(formatter, "read {}: {source}", path.display()),
            Self::ParsePin { path, source } => write!(formatter, "read {}: {source}", path.display()),
            Self::MissingChannel { path } => write!(
                formatter,
                "read {}: toolchain file must declare a nonempty toolchain.channel",
                path.display()
            ),
        }
    }
}

impl std::error::Error for ToolchainError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ReadPin { source, .. } => Some(source),
            Self::ParsePin { source, .. } => Some(source),
            Self::MissingChannel { .. } => None,
        }
    }
}

pub fn configure(command: &mut Command, engine_root: &Path) -> Result<(), ToolchainError> {
    configure_with_environment(command, engine_root, std::env::var_os("RUSTUP_TOOLCHAIN").is_some())
}

/// `path` with Rustup's `bin` directory appended, when `path` finds no `cargo`
/// but that directory has one; `None` otherwise.
///
/// An app opened from the desktop inherits the login session's `PATH`, which on
/// macOS leaves out the directory where Rustup installs `cargo` and `rustc`.
/// `cargo_home` is `CARGO_HOME`, and `home` the user's home directory, whose
/// `.cargo` Rustup uses when `CARGO_HOME` is unset.
pub fn path_with_cargo(path: Option<&OsStr>, cargo_home: Option<&OsStr>, home: Option<&Path>) -> Option<OsString> {
    let cargo = format!("cargo{}", std::env::consts::EXE_SUFFIX);
    let dirs: Vec<PathBuf> = path
        .map(|path| std::env::split_paths(path).collect())
        .unwrap_or_default();
    if dirs.iter().any(|dir| dir.join(&cargo).is_file()) {
        return None;
    }
    let bin = match cargo_home {
        Some(cargo_home) => Path::new(cargo_home).join("bin"),
        None => home?.join(".cargo").join("bin"),
    };
    if !bin.join(&cargo).is_file() {
        return None;
    }
    std::env::join_paths(dirs.into_iter().chain([bin])).ok()
}

fn configure_with_environment(
    command: &mut Command,
    engine_root: &Path,
    inherited: bool,
) -> Result<(), ToolchainError> {
    if inherited || command.get_envs().any(|(key, _)| key == OsStr::new("RUSTUP_TOOLCHAIN")) {
        return Ok(());
    }
    let path = engine_root.join("rust-toolchain.toml");
    let contents = match fs::read_to_string(&path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(source) => return Err(ToolchainError::ReadPin { path, source }),
    };
    let channel = channel(&path, &contents)?;
    command.env("RUSTUP_TOOLCHAIN", channel);
    Ok(())
}

fn channel(path: &Path, contents: &str) -> Result<String, ToolchainError> {
    let value: toml::Value = toml::from_str(contents).map_err(|source| ToolchainError::ParsePin {
        path: path.to_path_buf(),
        source,
    })?;
    value
        .get("toolchain")
        .and_then(|toolchain| toolchain.get("channel"))
        .and_then(toml::Value::as_str)
        .filter(|channel| !channel.is_empty())
        .map(String::from)
        .ok_or_else(|| ToolchainError::MissingChannel {
            path: path.to_path_buf(),
        })
}

#[cfg(test)]
#[path = "tests/toolchain.rs"]
mod tests;

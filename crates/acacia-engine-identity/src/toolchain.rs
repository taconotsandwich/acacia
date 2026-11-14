use std::{
    ffi::{OsStr, OsString},
    format, fs, io,
    path::{Path, PathBuf},
    process::Command,
    string::{String, ToString},
    vec::Vec,
};

pub fn configure(command: &mut Command, engine_root: &Path) -> Result<(), String> {
    configure_with_environment(
        command,
        engine_root,
        std::env::var_os("RUSTUP_TOOLCHAIN").is_some(),
    )
}

/// `path` with Rustup's `bin` directory appended, when `path` finds no `cargo`
/// but that directory has one; `None` otherwise.
///
/// An app opened from the desktop inherits the login session's `PATH`, which on
/// macOS leaves out the directory where Rustup installs `cargo` and `rustc`.
/// `cargo_home` is `CARGO_HOME`, and `home` the user's home directory, whose
/// `.cargo` Rustup uses when `CARGO_HOME` is unset.
pub fn path_with_cargo(
    path: Option<&OsStr>,
    cargo_home: Option<&OsStr>,
    home: Option<&Path>,
) -> Option<OsString> {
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
) -> Result<(), String> {
    if inherited
        || command
            .get_envs()
            .any(|(key, _)| key == OsStr::new("RUSTUP_TOOLCHAIN"))
    {
        return Ok(());
    }
    let path = engine_root.join("rust-toolchain.toml");
    let contents = match fs::read_to_string(&path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("read {}: {error}", path.display())),
    };
    let channel =
        channel(&contents).map_err(|error| format!("read {}: {error}", path.display()))?;
    command.env("RUSTUP_TOOLCHAIN", channel);
    Ok(())
}

fn channel(contents: &str) -> Result<String, String> {
    let value: toml::Value = toml::from_str(contents).map_err(|error| error.to_string())?;
    value
        .get("toolchain")
        .and_then(|toolchain| toolchain.get("channel"))
        .and_then(toml::Value::as_str)
        .filter(|channel| !channel.is_empty())
        .map(String::from)
        .ok_or_else(|| "toolchain file must declare a nonempty toolchain.channel".into())
}

#[cfg(test)]
#[path = "tests/toolchain.rs"]
mod tests;

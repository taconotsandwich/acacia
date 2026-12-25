use std::{
    ffi::{OsStr, OsString},
    format, fs, io,
    path::{Path, PathBuf},
    process::Command,
    string::String,
    vec::Vec,
};

use acacia_paths::install::InstallLayout;

/// Why reading or applying the engine's `rust-toolchain.toml` pin failed.
#[derive(Debug, thiserror::Error)]
pub enum ToolchainError {
    #[error("read {}: {source}", path.display())]
    ReadPin { path: PathBuf, source: io::Error },
    #[error("read {}: {source}", path.display())]
    ParsePin { path: PathBuf, source: toml::de::Error },
    #[error("read {}: toolchain file must declare a nonempty toolchain.channel", path.display())]
    MissingChannel { path: PathBuf },
}

/// The operating system's libraries that engine crates link on Linux: the
/// `links` key of the crate that binds each, and the library's file name.
///
/// Every Linux desktop has these files. The names a linker looks for without
/// being told, and the `pkg-config` entries the crates' build scripts ask for,
/// come only with development packages.
const LINUX_SYSTEM_LIBRARIES: [(&str, &str); 2] = [("alsa", "libasound.so.2"), ("libudev", "libudev.so.1")];

/// The variable that names the assembler to the build script of the AV1
/// decoder, which otherwise looks for `nasm` on `PATH`.
const NASM_ENV: &str = "NASM";

/// Readies a `cargo` command that compiles engine crates: it runs the [pinned
/// toolchain](pin), [links the system libraries](link_system_libraries) and
/// [assembles with the install's nasm](use_shipped_nasm).
pub fn configure(command: &mut Command, engine_root: &Path) -> Result<(), ToolchainError> {
    link_system_libraries(command);
    use_shipped_nasm(command);
    pin(command, engine_root)
}

/// Makes a `cargo` or `rustc` command run the Rust toolchain the engine at
/// `engine_root` pins, unless the caller's environment or the command names
/// one.
pub fn pin(command: &mut Command, engine_root: &Path) -> Result<(), ToolchainError> {
    pin_with_environment(command, engine_root, std::env::var_os("RUSTUP_TOOLCHAIN").is_some())
}

/// Makes a `cargo` command link the Linux system libraries that engine crates
/// bind, ALSA and libudev, by their file names in what it builds for this
/// host, so it needs no development packages. The command takes the settings
/// as arguments, so this comes before any `--`.
pub fn link_system_libraries(command: &mut Command) {
    for setting in system_library_settings(std::env::consts::OS, std::env::consts::ARCH) {
        command.arg("--config").arg(setting);
    }
}

/// Makes a `cargo` command assemble engine crates with the nasm that the
/// install of the running tool carries, unless the caller's environment or
/// the command names one. An install without one leaves the command to `PATH`.
pub fn use_shipped_nasm(command: &mut Command) {
    let shipped =
        InstallLayout::current().and_then(|layout| layout.bundle().map(|bundle| bundle.nasm_dir().join("nasm")));
    use_nasm_with_environment(command, shipped, std::env::var_os(NASM_ENV).is_some());
}

fn use_nasm_with_environment(command: &mut Command, shipped: Option<PathBuf>, inherited: bool) {
    if inherited || command.get_envs().any(|(key, _)| key == OsStr::new(NASM_ENV)) {
        return;
    }
    if let Some(nasm) = shipped.filter(|nasm| nasm.is_file()) {
        command.env(NASM_ENV, nasm);
    }
}

/// The cargo settings that stand in for the build scripts of the crates that
/// bind [`LINUX_SYSTEM_LIBRARIES`], for the target of a host with this `os` and
/// `arch`; none on another system. A cross build's target keeps its own.
fn system_library_settings(os: &str, arch: &str) -> Vec<String> {
    if os != "linux" {
        return Vec::new();
    }
    LINUX_SYSTEM_LIBRARIES
        .iter()
        .map(|(links, file)| {
            format!("target.{arch}-unknown-linux-gnu.{links}.rustc-link-lib=[\"dylib:+verbatim={file}\"]")
        })
        .collect()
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

fn pin_with_environment(command: &mut Command, engine_root: &Path, inherited: bool) -> Result<(), ToolchainError> {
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

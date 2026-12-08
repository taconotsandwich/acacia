use std::{
    collections::BTreeSet,
    ffi::OsStr,
    io,
    path::{Path, PathBuf},
    process::Command,
};

#[cfg(not(unix))]
use std::ffi::OsString;

#[cfg(windows)]
use std::os::windows::ffi::OsStringExt as _;

#[cfg(unix)]
const VERIFY_PROCESS_TOKEN_ENV: &str = "ACACIA_VERIFY_PROCESS_TOKEN";

pub(in crate::scenario) fn prepare_command_environment(
    command: &mut Command,
    filesystem_root: &Path,
) -> Result<(), String> {
    #[cfg(unix)]
    let verify_process_token = std::env::var_os(VERIFY_PROCESS_TOKEN_ENV);
    #[cfg(not(unix))]
    let verify_process_token: Option<OsString> = None;
    prepare_command_environment_with_verifier_token(command, filesystem_root, verify_process_token.as_deref())
}

pub(in crate::scenario) fn prepare_command_environment_with_verifier_token(
    command: &mut Command,
    filesystem_root: &Path,
    verify_process_token: Option<&OsStr>,
) -> Result<(), String> {
    let cargo_home = validated_cargo_home(filesystem_root)?;
    prepare_command_environment_with_cargo_home(command, filesystem_root, &cargo_home, verify_process_token)
}

pub(in crate::scenario) fn prepare_command_environment_with_cargo_home(
    command: &mut Command,
    filesystem_root: &Path,
    cargo_home: &Path,
    verify_process_token: Option<&OsStr>,
) -> Result<(), String> {
    require_no_cargo_config(cargo_home, "child Cargo home")?;
    let canonical_filesystem_root = filesystem_root.canonicalize().map_err(|error| {
        format!(
            "canonicalize platform-build filesystem root `{}`: {error}",
            filesystem_root.display()
        )
    })?;
    for ancestor in filesystem_root.ancestors() {
        require_no_cargo_config(&ancestor.join(".cargo"), "fixture ancestor")?;
    }
    if canonical_filesystem_root != filesystem_root {
        for ancestor in canonical_filesystem_root.ancestors() {
            require_no_cargo_config(&ancestor.join(".cargo"), "fixture ancestor")?;
        }
    }
    let scenario_root = scenario_root(filesystem_root)?;
    let home = validated_scenario_directory(&scenario_root.join(".acacia-acceptance-platform-home"), "platform home")?;
    let temporary = validated_scenario_directory(
        &scenario_root.join(".acacia-acceptance-platform-tmp"),
        "platform temporary directory",
    )?;
    #[cfg(windows)]
    let windows = validated_windows_root()?;
    command.env_clear();
    command.current_dir(filesystem_root);
    command
        .env("CARGO_HOME", cargo_home)
        .env("HOME", &home)
        .env("RUSTC_WRAPPER", "")
        .env("RUSTC_WORKSPACE_WRAPPER", "")
        .env("RUSTFLAGS", "")
        .env("CARGO_ENCODED_RUSTFLAGS", "")
        .env("CARGO_INCREMENTAL", "0");
    // Nested builds share the caller's build-job budget; the cleared
    // environment would otherwise let each one use every core.
    if let Some(jobs) = std::env::var_os("CARGO_BUILD_JOBS") {
        command.env("CARGO_BUILD_JOBS", jobs);
    }
    #[cfg(unix)]
    {
        command.env("TMPDIR", temporary);
        if let Some(token) = verify_process_token {
            command.env(VERIFY_PROCESS_TOKEN_ENV, token);
        }
    }
    #[cfg(windows)]
    command
        .env("TEMP", &temporary)
        .env("TMP", temporary)
        .env("USERPROFILE", home)
        .env("SystemRoot", &windows)
        .env("WINDIR", windows);
    Ok(())
}

pub(super) fn validated_cargo_home(filesystem_root: &Path) -> Result<PathBuf, String> {
    let scenario_root = scenario_root(filesystem_root)?;
    let cargo_home = validated_scenario_directory(
        &scenario_root.join(".acacia-acceptance-platform-cargo-home"),
        "platform Cargo home",
    )?;
    require_no_cargo_config(&cargo_home, "scenario-owned Cargo home")?;
    Ok(cargo_home)
}

pub(in crate::scenario) fn set_controlled_command_path(
    command: &mut Command,
    prefixes: &[PathBuf],
) -> Result<(), String> {
    let mut entries = Vec::new();
    let mut retained = BTreeSet::new();
    for path in prefixes.iter().cloned().chain(system_command_directories()?) {
        let canonical = path.canonicalize().map_err(|error| {
            format!(
                "canonicalize platform-build PATH directory `{}`: {error}",
                path.display()
            )
        })?;
        if !canonical.is_dir() {
            return Err(format!(
                "platform-build PATH entry `{}` is not a directory",
                canonical.display()
            ));
        }
        if retained.insert(canonical.clone()) {
            entries.push(canonical);
        }
    }
    let path = std::env::join_paths(entries)
        .map_err(|error| format!("platform-build child PATH could not be composed: {error}"))?;
    command.env("PATH", path);
    Ok(())
}

pub(in crate::scenario) fn system_command_directories() -> Result<Vec<PathBuf>, String> {
    #[cfg(unix)]
    {
        ["/usr/bin", "/bin"]
            .into_iter()
            .map(PathBuf::from)
            .filter(|path| path.is_dir())
            .map(|path| {
                path.canonicalize()
                    .map_err(|error| format!("canonicalize platform system directory `{}`: {error}", path.display()))
            })
            .collect()
    }
    #[cfg(windows)]
    {
        let windows = validated_windows_root()?;
        [windows.join("System32"), windows]
            .into_iter()
            .filter(|path| path.is_dir())
            .map(|path| {
                path.canonicalize()
                    .map_err(|error| format!("canonicalize platform system directory `{}`: {error}", path.display()))
            })
            .collect()
    }
}

fn scenario_root(filesystem_root: &Path) -> Result<&Path, String> {
    filesystem_root.parent().ok_or_else(|| {
        format!(
            "platform-build filesystem root `{}` has no scenario parent",
            filesystem_root.display()
        )
    })
}

pub(in crate::scenario) fn validated_scenario_directory(candidate: &Path, label: &str) -> Result<PathBuf, String> {
    match candidate.symlink_metadata() {
        Ok(metadata) if !metadata.file_type().is_dir() => {
            return Err(format!("{label} `{}` is not a real directory", candidate.display()));
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            std::fs::create_dir(candidate)
                .map_err(|error| format!("create {label} `{}`: {error}", candidate.display()))?;
        }
        Err(error) => {
            return Err(format!("inspect {label} `{}`: {error}", candidate.display()));
        }
    }
    let canonical = candidate
        .canonicalize()
        .map_err(|error| format!("canonicalize {label} `{}`: {error}", candidate.display()))?;
    if canonical != candidate {
        return Err(format!(
            "{label} `{}` is not canonical `{}`",
            candidate.display(),
            canonical.display()
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        let mut permissions = canonical
            .metadata()
            .map_err(|error| format!("inspect {label} permissions: {error}"))?
            .permissions();
        permissions.set_mode(0o700);
        std::fs::set_permissions(&canonical, permissions).map_err(|error| format!("make {label} private: {error}"))?;
    }
    Ok(canonical)
}

#[cfg(windows)]
fn validated_windows_root() -> Result<PathBuf, String> {
    let mut buffer = vec![0_u16; 32_768];
    let length = unsafe { get_windows_directory_w(buffer.as_mut_ptr(), buffer.len() as u32) };
    if length == 0 {
        return Err(format!(
            "query Windows directory from the operating system: {}",
            std::io::Error::last_os_error()
        ));
    }
    if length as usize >= buffer.len() {
        return Err(format!(
            "Windows directory requires {length} UTF-16 units, exceeding the fixed host buffer"
        ));
    }
    canonical_windows_root(
        "operating-system Windows directory",
        PathBuf::from(OsString::from_wide(&buffer[..length as usize])),
    )
}

#[cfg(any(windows, test))]
pub(super) fn canonical_windows_root(name: &str, path: PathBuf) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err(format!("{name} `{}` is not absolute", path.display()));
    }
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("canonicalize {name} `{}`: {error}", path.display()))?;
    if !canonical.is_dir() {
        return Err(format!("{name} `{}` is not a directory", canonical.display()));
    }
    Ok(canonical)
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    #[link_name = "GetWindowsDirectoryW"]
    fn get_windows_directory_w(buffer: *mut u16, size: u32) -> u32;
}

fn require_no_cargo_config(directory: &Path, owner: &str) -> Result<(), String> {
    for file_name in ["config", "config.toml"] {
        let path = directory.join(file_name);
        match path.symlink_metadata() {
            Ok(_) => {
                return Err(format!(
                    "platform-build {owner} contains ambient Cargo configuration at {}",
                    path.display()
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "inspect platform-build {owner} configuration entry `{}`: {error}",
                    path.display()
                ));
            }
        }
    }
    Ok(())
}

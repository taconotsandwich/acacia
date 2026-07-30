use std::{collections::BTreeSet, io, path::PathBuf, process::Command};

/// Tool probes use only retained absolute executables plus this minimal host
/// command substrate. On macOS, NDK target wrappers require `/usr/bin/env`,
/// `bash`, and `dirname`; those system programs are intentionally not included
/// in the NDK-owned executable identity token.
pub(super) fn prepare_host_tool_command(command: &mut Command) -> io::Result<()> {
    command.env_clear();
    let path = std::env::join_paths(system_command_directories())
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    command.env("PATH", path);
    for variable in ["HOME", "RUSTUP_HOME", "CARGO_HOME"] {
        if let Some(value) = validated_host_directory(variable)? {
            command.env(variable, value);
        }
    }
    #[cfg(unix)]
    if let Some(value) = validated_host_directory("TMPDIR")? {
        command.env("TMPDIR", value);
    }
    #[cfg(windows)]
    {
        let windows = windows_directory()?;
        command.env("SystemRoot", &windows).env("WINDIR", windows);
    }
    Ok(())
}

fn validated_host_directory(variable: &str) -> io::Result<Option<PathBuf>> {
    let Some(path) = std::env::var_os(variable).map(PathBuf::from) else {
        return Ok(None);
    };
    if !path.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{variable} is not an absolute host directory"),
        ));
    }
    let canonical = path.canonicalize()?;
    if !canonical.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{variable} is not a host directory"),
        ));
    }
    Ok(Some(canonical))
}

fn system_command_directories() -> Vec<PathBuf> {
    let mut directories = BTreeSet::new();
    #[cfg(unix)]
    for path in [PathBuf::from("/usr/bin"), PathBuf::from("/bin")] {
        if let Ok(canonical) = path.canonicalize() {
            if canonical.is_dir() {
                directories.insert(canonical);
            }
        }
    }
    #[cfg(windows)]
    if let Ok(windows) = windows_directory() {
        for path in [windows.join("System32"), windows] {
            if let Ok(canonical) = path.canonicalize() {
                if canonical.is_dir() {
                    directories.insert(canonical);
                }
            }
        }
    }
    directories.into_iter().collect()
}

#[cfg(windows)]
fn windows_directory() -> io::Result<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt as _};

    let mut buffer = vec![0_u16; 32_768];
    let length = unsafe { get_windows_directory_w(buffer.as_mut_ptr(), buffer.len() as u32) };
    if length == 0 {
        return Err(io::Error::last_os_error());
    }
    if length as usize >= buffer.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Windows directory exceeds the fixed host buffer",
        ));
    }
    PathBuf::from(OsString::from_wide(&buffer[..length as usize])).canonicalize()
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    #[link_name = "GetWindowsDirectoryW"]
    fn get_windows_directory_w(buffer: *mut u16, size: u32) -> u32;
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    #[test]
    fn probe_environment_removes_loader_and_shell_injection() {
        let mut command = Command::new("tool");
        command
            .env("LD_PRELOAD", "/hostile")
            .env("DYLD_INSERT_LIBRARIES", "/hostile")
            .env("BASH_ENV", "/hostile")
            .env("ENV", "/hostile");
        prepare_host_tool_command(&mut command).unwrap();
        let environment = command
            .get_envs()
            .map(|(name, value)| (name.to_os_string(), value.map(ToOwned::to_owned)))
            .collect::<std::collections::BTreeMap<_, _>>();
        for variable in ["LD_PRELOAD", "DYLD_INSERT_LIBRARIES", "BASH_ENV", "ENV"] {
            assert!(!environment.contains_key(OsStr::new(variable)));
        }
        let path = environment
            .get(OsStr::new("PATH"))
            .and_then(Option::as_deref)
            .unwrap();
        assert_eq!(
            std::env::split_paths(path).collect::<Vec<_>>(),
            system_command_directories()
        );
    }
}

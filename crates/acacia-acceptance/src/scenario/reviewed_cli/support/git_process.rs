#[cfg(test)]
use std::ffi::OsString;
use std::{
    ffi::OsStr,
    fs::{self, OpenOptions},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use super::inventory::read_bounded_artifact_file;
use crate::{
    bounded_process::{display_output, run_bounded},
    executable_artifact::ExecutableFileIdentity,
    scenario::{
        prepare_command_environment, set_controlled_command_path, system_command_directories,
    },
};

const GIT_TIMEOUT: Duration = Duration::from_secs(30);
const GIT_PATH_ENV: &str = "ACACIA_ACCEPTANCE_GIT_PATH";

pub(in crate::scenario) fn create_isolated_git_config(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err(format!(
            "isolated Git config path is not absolute: {}",
            path.display()
        ));
    }
    let parent = path
        .parent()
        .ok_or_else(|| "isolated Git config has no parent directory".to_owned())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("create isolated Git config parent: {error}"))?;
    let file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(|error| format!("create isolated Git config {}: {error}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        file.set_permissions(std::fs::Permissions::from_mode(0o400))
            .map_err(|error| format!("make isolated Git config read-only: {error}"))?;
    }
    file.sync_all()
        .map_err(|error| format!("sync isolated Git config: {error}"))?;
    path.canonicalize().map_err(|error| {
        format!(
            "canonicalize isolated Git config {}: {error}",
            path.display()
        )
    })
}

pub(in crate::scenario) fn apply_isolated_git_environment(
    command: &mut Command,
    global_config: &Path,
) {
    let inherited = std::env::vars_os()
        .map(|(name, _)| name)
        .chain(command.get_envs().map(|(name, _)| name.to_os_string()))
        .collect::<Vec<_>>();
    for name in inherited {
        if is_git_environment_variable(&name) {
            command.env_remove(name);
        }
    }
    command
        .env("GIT_CONFIG_GLOBAL", global_config)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0");
}

fn isolated_git_command(
    repository: &Path,
    global_config: &Path,
) -> Result<(Command, ExecutableFileIdentity), String> {
    let executable = controlled_git_executable()?;
    let mut command = Command::new(executable.canonical_path());
    prepare_command_environment(&mut command, repository)?;
    set_controlled_command_path(&mut command, &[])?;
    apply_isolated_git_environment(&mut command, global_config);
    Ok((command, executable))
}

pub(in crate::scenario) fn run_git_bytes(
    repository: &Path,
    global_config: &Path,
    arguments: &[&str],
    description: &str,
) -> Result<Vec<u8>, String> {
    run_git_bytes_with_environment(repository, global_config, arguments, description, &[])
}

pub(in crate::scenario) fn run_git_output(
    repository: &Path,
    global_config: &Path,
    arguments: &[&str],
    description: &str,
) -> Result<(Vec<u8>, Vec<u8>), String> {
    run_git_output_with_environment(repository, global_config, arguments, description, &[])
}

pub(in crate::scenario) fn run_git_bytes_with_environment(
    repository: &Path,
    global_config: &Path,
    arguments: &[&str],
    description: &str,
    environment: &[(&str, &str)],
) -> Result<Vec<u8>, String> {
    run_git_output_with_environment(
        repository,
        global_config,
        arguments,
        description,
        environment,
    )
    .map(|(stdout, _)| stdout)
}

fn run_git_output_with_environment(
    repository: &Path,
    global_config: &Path,
    arguments: &[&str],
    description: &str,
    environment: &[(&str, &str)],
) -> Result<(Vec<u8>, Vec<u8>), String> {
    validate_isolated_git_config(global_config)?;
    let (mut command, executable) = isolated_git_command(repository, global_config)?;
    command.args(arguments);
    command.envs(environment.iter().copied());
    let execution = run_bounded(&mut command, description, GIT_TIMEOUT);
    let validation = executable
        .validate_unchanged()
        .map_err(|error| format!("Git executable changed during {description}: {error}"));
    let config_validation = validate_isolated_git_config(global_config)
        .map_err(|error| format!("Git configuration changed during {description}: {error}"));
    let output = match (execution, validation, config_validation) {
        (Ok(output), Ok(()), Ok(())) => output,
        (Err(error), Ok(()), Ok(())) => return Err(error),
        (Ok(_), Err(error), Ok(())) | (Ok(_), Ok(()), Err(error)) => return Err(error),
        (execution, validation, config) => {
            let mut failures = Vec::new();
            if let Err(error) = execution {
                failures.push(error);
            }
            if let Err(error) = validation {
                failures.push(error);
            }
            if let Err(error) = config {
                failures.push(error);
            }
            return Err(failures.join("; "));
        }
    };
    if !output.status.success() {
        return Err(format!(
            "{description} exited with {}; stdout: {}; stderr: {}",
            output.status,
            display_output(&output.stdout),
            display_output(&output.stderr)
        ));
    }
    Ok((output.stdout, output.stderr))
}

pub(in crate::scenario) fn validate_isolated_git_config(path: &Path) -> Result<(), String> {
    let bytes = read_bounded_artifact_file(path, Some(0))?;
    if bytes.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "isolated Git config {} is not exactly empty",
            path.display()
        ))
    }
}

fn controlled_git_executable() -> Result<ExecutableFileIdentity, String> {
    if let Some(configured) = std::env::var_os(GIT_PATH_ENV).filter(|value| !value.is_empty()) {
        return ExecutableFileIdentity::capture(PathBuf::from(configured))
            .map_err(|error| format!("capture {GIT_PATH_ENV}: {error}"));
    }
    let file_name = format!("git{}", std::env::consts::EXE_SUFFIX);
    for directory in system_command_directories()? {
        let candidate = directory.join(&file_name);
        if candidate.is_file() {
            return ExecutableFileIdentity::capture(candidate)
                .map_err(|error| format!("capture controlled Git executable: {error}"));
        }
    }
    Err(format!(
        "no controlled `{file_name}` exists in the operating-system command directories; set \
         {GIT_PATH_ENV} to one absolute canonical executable"
    ))
}

pub(in crate::scenario) fn run_git_text(
    repository: &Path,
    global_config: &Path,
    arguments: &[&str],
    description: &str,
) -> Result<String, String> {
    let bytes = run_git_bytes(repository, global_config, arguments, description)?;
    let text = String::from_utf8(bytes)
        .map_err(|_| format!("{description} returned stdout that is not UTF-8"))?;
    let line = text.strip_suffix('\n').unwrap_or(&text);
    let line = line.strip_suffix('\r').unwrap_or(line);
    Ok(line.to_owned())
}

pub(in crate::scenario) fn run_git_line(
    repository: &Path,
    global_config: &Path,
    arguments: &[&str],
    description: &str,
) -> Result<String, String> {
    let line = run_git_text(repository, global_config, arguments, description)?;
    if line.is_empty() || line.contains('\n') || line.contains('\r') {
        return Err(format!(
            "{description} did not return one non-empty exact line"
        ));
    }
    Ok(line)
}

pub(in crate::scenario) fn read_file_at_commit(
    repository: &Path,
    global_config: &Path,
    commit: &str,
    file: &str,
) -> Result<Vec<u8>, String> {
    if commit.is_empty() || file.is_empty() || file.contains(':') {
        return Err("reviewed Git blob identity is empty or ambiguous".to_owned());
    }
    run_git_bytes(
        repository,
        global_config,
        &[
            "-c",
            "safe.bareRepository=all",
            "show",
            &format!("{commit}:{file}"),
        ],
        &format!(
            "read `{file}` at commit `{commit}` in {}",
            repository.display()
        ),
    )
}

fn is_git_environment_variable(name: &OsStr) -> bool {
    name.to_string_lossy()
        .to_ascii_uppercase()
        .starts_with("GIT_")
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn create() -> Self {
            for _ in 0..128 {
                let path = std::env::temp_dir().join(format!(
                    "acacia-git-environment-test-{}-{}",
                    std::process::id(),
                    NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
                ));
                match fs::create_dir(&path) {
                    Ok(()) => return Self(path.canonicalize().unwrap()),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(error) => panic!("create Git-environment test directory: {error}"),
                }
            }
            panic!("no unique Git-environment test directory was available");
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn effective_environment(command: &Command) -> Vec<(OsString, Option<OsString>)> {
        command
            .get_envs()
            .map(|(name, value)| (name.to_os_string(), value.map(OsStr::to_os_string)))
            .collect()
    }

    #[test]
    fn isolated_git_environment_removes_inherited_repository_and_config_overrides() {
        let temporary = TestDirectory::create();
        let config = create_isolated_git_config(&temporary.0.join("gitconfig")).unwrap();
        let mut command = Command::new("git");
        command
            .env("GIT_DIR", "/hostile/repository")
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "alias.status")
            .env("GIT_CONFIG_VALUE_0", "!false");

        apply_isolated_git_environment(&mut command, &config);
        let environment = effective_environment(&command);

        for hostile in [
            "GIT_DIR",
            "GIT_CONFIG_COUNT",
            "GIT_CONFIG_KEY_0",
            "GIT_CONFIG_VALUE_0",
        ] {
            assert!(
                environment
                    .iter()
                    .any(|(name, value)| name == hostile && value.is_none()),
                "{hostile} was not explicitly removed: {environment:?}"
            );
        }
        for (name, expected) in [
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_ATTR_NOSYSTEM", "1"),
            ("GIT_TERMINAL_PROMPT", "0"),
        ] {
            assert!(
                environment.iter().any(|(observed, value)| {
                    observed == name && value.as_deref() == Some(OsStr::new(expected))
                }),
                "{name} was not controlled: {environment:?}"
            );
        }
        assert!(environment.iter().any(|(name, value)| {
            name == "GIT_CONFIG_GLOBAL" && value.as_deref() == Some(config.as_os_str())
        }));
    }

    #[test]
    fn isolated_git_command_binds_one_absolute_executable_and_controlled_path() {
        let temporary = TestDirectory::create();
        let repository = temporary.0.join("repository");
        fs::create_dir(&repository).unwrap();
        let config = create_isolated_git_config(&temporary.0.join("gitconfig")).unwrap();
        let (command, executable) = isolated_git_command(&repository, &config).unwrap();

        assert_eq!(command.get_program(), executable.canonical_path());
        assert!(executable.canonical_path().is_absolute());
        assert_eq!(command.get_current_dir(), Some(repository.as_path()));
        executable.validate_unchanged().unwrap();

        let environment = effective_environment(&command);
        let path = environment
            .iter()
            .find_map(|(name, value)| (name == "PATH").then_some(value.as_ref()))
            .flatten()
            .unwrap();
        assert!(!std::env::split_paths(path).collect::<Vec<_>>().is_empty());
        for hostile in ["LD_PRELOAD", "DYLD_INSERT_LIBRARIES"] {
            assert!(
                !environment
                    .iter()
                    .any(|(name, value)| { name == hostile && value.as_ref().is_some() }),
                "{hostile} survived in {environment:?}"
            );
        }
        assert!(environment.iter().any(|(name, value)| {
            name == "RUSTC_WRAPPER" && value.as_deref() == Some(OsStr::new(""))
        }));
    }
}

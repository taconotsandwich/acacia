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

    for hostile in ["GIT_DIR", "GIT_CONFIG_COUNT", "GIT_CONFIG_KEY_0", "GIT_CONFIG_VALUE_0"] {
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
            environment
                .iter()
                .any(|(observed, value)| { observed == name && value.as_deref() == Some(OsStr::new(expected)) }),
            "{name} was not controlled: {environment:?}"
        );
    }
    assert!(
        environment
            .iter()
            .any(|(name, value)| { name == "GIT_CONFIG_GLOBAL" && value.as_deref() == Some(config.as_os_str()) })
    );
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
    assert!(
        environment
            .iter()
            .any(|(name, value)| { name == "RUSTC_WRAPPER" && value.as_deref() == Some(OsStr::new("")) })
    );
}

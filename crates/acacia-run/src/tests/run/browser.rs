use super::*;

#[test]
fn builds_default_browser_commands_for_desktop_hosts() {
    let url = "http://127.0.0.1:4321/?inspect.connect=%2Finspect&inspect.token=00";
    assert_eq!(
        browser_launch_command("macos", url).unwrap(),
        BrowserLaunchCommand {
            program: "open",
            args: vec![url.to_string()],
        }
    );
    assert_eq!(
        browser_launch_command("windows", url).unwrap(),
        BrowserLaunchCommand {
            program: "rundll32",
            args: vec!["url.dll,FileProtocolHandler".to_string(), url.to_string()],
        }
    );
    assert_eq!(
        browser_launch_command("linux", url).unwrap(),
        BrowserLaunchCommand {
            program: "xdg-open",
            args: vec![url.to_string()],
        }
    );
}

#[test]
fn rejects_unknown_browser_launcher_hosts() {
    let err = browser_launch_command("unknown-os", "http://127.0.0.1/").unwrap_err();
    assert!(matches!(err, RunError::UnsupportedBrowserHostOs { os } if os == "unknown-os"));
}

#[test]
fn an_opener_that_does_not_exist_is_an_error() {
    let temp = tempfile::tempdir().unwrap();
    let error = PageOpener::start(&mut Command::new(temp.path().join("missing"))).unwrap_err();
    assert!(matches!(error, RunError::BrowserSpawn { .. }), "{error}");
}

#[cfg(unix)]
#[test]
fn an_opener_fails_only_once_it_ended_without_success() {
    use crate::run::tests::{lock_script_spawn_test, wait_until, write_unix_script};

    let _guard = lock_script_spawn_test();
    let temp = tempfile::tempdir().unwrap();
    let script = "while [ ! -e end ]; do sleep 0.02; done\nexit $(cat end)";
    let script = write_unix_script(temp.path(), "opener.sh", script);
    for status in [0, 3] {
        let mut opener = PageOpener::start(Command::new(&script).current_dir(temp.path())).unwrap();
        opener.check().unwrap();
        std::fs::write(temp.path().join("part"), status.to_string()).unwrap();
        std::fs::rename(temp.path().join("part"), temp.path().join("end")).unwrap();
        wait_until(|| opener.process.try_wait().unwrap().is_some());
        match opener.check() {
            Ok(()) => assert_eq!(status, 0),
            Err(RunError::BrowserNonZeroExit { status: exit }) => assert_eq!(exit.code(), Some(status)),
            Err(error) => panic!("{error}"),
        }
        std::fs::remove_file(temp.path().join("end")).unwrap();
    }
}

/// A terminal sends its Ctrl-C to a process group, which must not be the one of
/// the browser.
#[cfg(target_os = "linux")]
#[test]
fn an_opener_runs_in_a_process_group_of_its_own() {
    use crate::run::tests::{lock_script_spawn_test, write_unix_script};

    let _guard = lock_script_spawn_test();
    let temp = tempfile::tempdir().unwrap();
    let script = write_unix_script(temp.path(), "opener.sh", "cut -d ' ' -f 5 /proc/$$/stat > group");
    let mut opener = PageOpener::start(Command::new(script).current_dir(temp.path())).unwrap();
    assert!(opener.process.wait().unwrap().success());
    let group = std::fs::read_to_string(temp.path().join("group")).unwrap();
    assert_eq!(group.trim(), opener.process.id().to_string());
}

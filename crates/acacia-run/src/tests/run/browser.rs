use super::*;
use crate::run::tests::page_launch_values;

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
fn a_page_reads_back_every_launch_value_of_its_query() {
    let values = [
        ("game.empty", ""),
        ("game.name", "J\u{f6}rg & \u{65e5}\u{672c} \u{1f3ae}"),
        ("game.text", "a=b&c=d+e%20f?g#h/i:j\"k'l\\m\tn"),
        ("net.connect", "ws://127.0.0.1:7777/play?room=1&seat=2"),
    ];
    let query = launch_query(values);
    assert!(query.starts_with('?') && query.is_ascii(), "{query}");
    assert!(!query[1..].contains(['?', '#', '+', ' ']), "{query}");
    let expected = values.map(|(key, value)| (key.to_owned(), value.to_owned()));
    assert_eq!(page_launch_values(&query), expected.into());
}

#[test]
fn a_query_encodes_every_byte_that_is_not_unreserved() {
    assert_eq!(
        launch_query([("a.b", "Az09-._~"), ("c", "/ +%&=\u{e9}")]),
        "?a.b=Az09-._~&c=%2F%20%2B%25%26%3D%C3%A9"
    );
    assert_eq!(launch_query([]), "");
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

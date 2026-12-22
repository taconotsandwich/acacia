use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};

#[cfg(unix)]
use acacia_editor_protocol::editor_lock::HostMode;
#[cfg(unix)]
use acacia_paths::install::Tool;

use super::*;
#[cfg(unix)]
use crate::test_support::{fake_tool, stand_in_endpoint, stand_in_install, wait_until_gone};

fn arguments(options: &HeadlessOptions) -> Vec<OsString> {
    host_command(Path::new("/opt/acacia"), Path::new("/work/forest"), options)
        .get_args()
        .map(OsStr::to_owned)
        .collect()
}

/// The names of the files in the editor folder of `project`.
fn editor_files(project: &Path) -> Vec<String> {
    let entries = fs::read_dir(editor_dir(project)).unwrap();
    entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

#[test]
fn a_host_is_told_its_project_and_the_options_that_were_given() {
    let project = ["internal", "editor-host", "--project", "/work/forest"];
    assert_eq!(arguments(&HeadlessOptions::default()), project);
    assert_eq!(
        arguments(&HeadlessOptions {
            socket: Some("/run/forest.sock".into()),
            idle_timeout: Some(Duration::from_secs(90)),
        }),
        [
            project.as_slice(),
            &["--socket", "/run/forest.sock", "--idle-timeout", "90"]
        ]
        .concat()
    );
}

#[test]
fn a_host_is_started_like_every_editor_process() {
    let command = host_command(
        Path::new("/opt/acacia"),
        Path::new("/work/forest"),
        &HeadlessOptions::default(),
    );
    let environment: BTreeMap<_, _> = command.get_envs().collect();
    assert_eq!(command.get_program(), "/opt/acacia");
    assert_eq!(
        environment.get(OsStr::new("ACACIA_EDITOR_PROJECT")),
        Some(&Some(OsStr::new("/work/forest")))
    );
}

#[cfg(unix)]
#[test]
fn a_host_is_ready_once_its_record_says_where_it_answers() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    fs::create_dir(&project).unwrap();
    let host = stand_in_install(temp.path()).with_file_name(Tool::Cli.file_name());

    let mut launch = spawn_host(&host, &project, &HeadlessOptions::default()).unwrap();
    let pid = launch.child.id();
    let record = launch.follow(&project, &AtomicBool::new(false)).unwrap();

    assert_eq!(
        record,
        EditorRecord {
            pid,
            mode: HostMode::Headless,
            endpoint: Some(stand_in_endpoint()),
        }
    );
    assert!(launch.child.try_wait().unwrap().is_none(), "a ready host runs on");
    assert!(editor_files(&project).contains(&format!("host-{pid}.log")));
    fs::remove_dir_all(&project).unwrap();
    launch.child.wait().unwrap();
}

#[cfg(unix)]
#[test]
fn a_host_that_exits_gives_its_status_and_the_end_of_its_log() {
    let temp = tempfile::tempdir().unwrap();
    let host = fake_tool(temp.path(), Tool::Cli, "echo 'no .NET SDK' >&2\nexit 3");

    let mut launch = spawn_host(&host, temp.path(), &HeadlessOptions::default()).unwrap();
    let error = launch.follow(temp.path(), &AtomicBool::new(false)).unwrap_err();

    let log = editor_dir(temp.path()).join(format!("host-{}.log", launch.child.id()));
    let LauncherError::EditorExited {
        status,
        output,
        log: named,
    } = &error
    else {
        panic!("{error}");
    };
    assert!(status.contains('3'), "{status}");
    assert_eq!(output, "no .NET SDK");
    assert_eq!(*named, log.display().to_string());
}

#[cfg(unix)]
#[test]
fn stopping_a_start_stops_the_host() {
    let temp = tempfile::tempdir().unwrap();
    let host = fake_tool(temp.path(), Tool::Cli, "exec sleep 30");

    let mut launch = spawn_host(&host, temp.path(), &HeadlessOptions::default()).unwrap();
    let error = launch.follow(temp.path(), &AtomicBool::new(true)).unwrap_err();

    assert!(matches!(error, LauncherError::StartCancelled), "{error}");
    wait_until_gone(launch.child.id());
}

#[test]
fn a_socket_that_exists_is_refused_before_the_host_starts() {
    let temp = tempfile::tempdir().unwrap();
    let socket = temp.path().join("taken.sock");
    fs::write(&socket, "").unwrap();
    let options = HeadlessOptions {
        socket: Some(socket.clone()),
        idle_timeout: None,
    };

    let Err(error) = spawn_host(&temp.path().join("never-run"), temp.path(), &options) else {
        panic!("the socket is taken");
    };

    assert!(
        matches!(&error, LauncherError::SocketExists(path) if *path == socket.display().to_string()),
        "{error}"
    );
    assert!(!editor_dir(temp.path()).exists());
}

#[test]
fn a_host_that_cannot_be_started_is_named_and_leaves_no_log() {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("missing-host");

    let Err(error) = spawn_host(&missing, temp.path(), &HeadlessOptions::default()) else {
        panic!("there is no host to start");
    };

    assert!(
        matches!(&error, LauncherError::EditorSpawn { path, .. } if *path == missing.display().to_string()),
        "{error}"
    );
    assert_eq!(editor_files(temp.path()), Vec::<String>::new());
}

#[test]
fn a_log_that_cannot_be_made_is_named() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    fs::write(&project, "").unwrap();

    let Err(error) = spawn_host(Path::new("never-run"), &project, &HeadlessOptions::default()) else {
        panic!("the project is a file");
    };

    let directory = editor_dir(&project).display().to_string();
    assert!(
        matches!(&error, LauncherError::LaunchLog { path, .. } if *path == directory),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn a_host_keeps_writing_to_its_log_after_that_takes_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let staging = staging_log_path(dir.path());
    let stderr = File::create(&staging).unwrap();
    let mut child = Command::new("/bin/sh")
        .args(["-c", "read -r line; printf '%s\\n' \"$line\" >&2"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(stderr)
        .spawn()
        .unwrap();

    let renamed = rename_host_log(staging.clone(), dir.path(), child.id());
    let mut stdin = child.stdin.take().unwrap();
    std::io::Write::write_all(&mut stdin, b"host-warning-line\n").unwrap();
    assert!(child.wait().unwrap().success());

    assert_eq!(renamed, dir.path().join(format!("host-{}.log", child.id())));
    assert!(!staging.exists());
    assert_eq!(fs::read_to_string(&renamed).unwrap(), "host-warning-line\n");
}

#[test]
fn a_log_that_cannot_take_the_hosts_name_keeps_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let staging = staging_log_path(dir.path());
    fs::write(&staging, "early output").unwrap();
    fs::create_dir_all(dir.path().join("host-7.log/in-the-way")).unwrap();

    assert_eq!(rename_host_log(staging.clone(), dir.path(), 7), staging);
    assert_eq!(fs::read_to_string(&staging).unwrap(), "early output");
    assert_ne!(staging_log_path(dir.path()), staging);
}

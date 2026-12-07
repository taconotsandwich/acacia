use super::*;

#[cfg(unix)]
fn executable(directory: &Path, script: &str) -> PathBuf {
    use std::{
        io::Write,
        os::unix::fs::PermissionsExt,
        process::{Command, Stdio},
    };

    let path = directory.join("player");
    let contents = format!("#!/bin/sh\n{script}\n");
    // Write in a child so concurrent test forks cannot inherit a writable
    // descriptor and make executing the script fail with ETXTBSY.
    let mut writer = Command::new("tee")
        .arg(&path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let written = writer.stdin.take().unwrap().write_all(contents.as_bytes());
    let status = writer.wait().unwrap();
    written.unwrap();
    assert!(status.success(), "tee {}", path.display());
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[cfg(unix)]
#[test]
fn player_runs_from_its_bundle_directory_and_propagates_failures() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("payload"), "data").unwrap();
    let path = executable(directory.path(), "test -f payload");
    run_executable(&path, None, None, &|| false).unwrap();
    let path = executable(directory.path(), "exit 23");
    assert!(
        run_executable(&path, None, None, &|| false)
            .unwrap_err()
            .to_string()
            .contains("23")
    );
}

#[cfg(unix)]
#[test]
fn smoke_requires_a_live_player_and_stops_it_after_the_deadline() {
    let directory = tempfile::tempdir().unwrap();
    let path = executable(directory.path(), "exit 0");
    assert!(run_executable(&path, Some(Duration::from_secs(1)), None, &|| false).is_err());
    let path = executable(directory.path(), "exec sleep 30");
    let started = Instant::now();
    run_executable(&path, Some(Duration::from_millis(50)), None, &|| false).unwrap();
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn cross_target_run_fails_before_building() {
    let target = if cfg!(target_os = "windows") {
        TargetPlatform::Linux
    } else {
        TargetPlatform::Windows
    };
    let error = run_desktop(Path::new("/missing-project"), BuildProfile::Dev, target, None, None).unwrap_err();
    assert!(error.to_string().contains("cannot run target"));
}

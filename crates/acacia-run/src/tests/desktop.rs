use super::*;
use std::path::PathBuf;

#[cfg(unix)]
#[test]
fn player_runs_from_its_bundle_directory_and_propagates_failures() {
    let _guard = crate::run::tests::lock_script_spawn_test();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("player");
    std::fs::write(directory.path().join("payload"), "data").unwrap();
    acacia_process_supervisor::write_executable(&path, "#!/bin/sh\ntest -f payload\n".as_bytes())
        .expect("write the executable");
    run_executable(&path, None, None, &|| false).unwrap();
    acacia_process_supervisor::write_executable(&path, "#!/bin/sh\nexit 23\n".as_bytes())
        .expect("write the executable");
    let RunError::PlayerNonZeroExit { status } = run_executable(&path, None, None, &|| false).unwrap_err() else {
        panic!("expected PlayerNonZeroExit");
    };
    assert_eq!(status.code(), Some(23));
}

#[cfg(unix)]
#[test]
fn smoke_requires_a_live_player_and_stops_it_after_the_deadline() {
    let _guard = crate::run::tests::lock_script_spawn_test();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("player");
    acacia_process_supervisor::write_executable(&path, "#!/bin/sh\nexit 0\n".as_bytes()).expect("write the executable");
    assert!(matches!(
        run_executable(&path, Some(Duration::from_secs(1)), None, &|| false),
        Err(RunError::PlayerSmokeExitedEarly { .. })
    ));
    acacia_process_supervisor::write_executable(&path, "#!/bin/sh\nexec sleep 30\n".as_bytes())
        .expect("write the executable");
    let started = Instant::now();
    run_executable(&path, Some(Duration::from_millis(50)), None, &|| false).unwrap();
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[cfg(target_os = "linux")]
#[test]
fn running_player_drop_terminates_and_reaps_child() {
    let _guard = crate::run::tests::lock_script_spawn_test();
    let mut command = Command::new("sleep");
    command.arg("30");
    let (child, containment) = ProcessContainment::spawn(&mut command).unwrap();
    let pid = child.id();
    let player = RunningPlayer { child, containment };
    drop(player);

    let proc_dir = PathBuf::from(format!("/proc/{pid}"));
    let still_present = proc_dir.exists();
    if still_present {
        let _ = Command::new("kill").arg("-KILL").arg(pid.to_string()).status();
    }
    assert!(!still_present, "RunningPlayer drop must terminate and reap child");
}

#[test]
fn cross_target_run_fails_before_building() {
    let target = if cfg!(target_os = "windows") {
        TargetPlatform::Linux
    } else {
        TargetPlatform::Windows
    };
    let error = run_desktop(Path::new("/missing-project"), BuildProfile::Dev, target, None, None).unwrap_err();
    assert!(matches!(error, RunError::DesktopHostMismatch { target: t, .. } if t == target));
}

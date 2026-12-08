use super::*;

#[cfg(unix)]
#[test]
fn player_runs_from_its_bundle_directory_and_propagates_failures() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("player");
    std::fs::write(directory.path().join("payload"), "data").unwrap();
    acacia_fs::test_support::write_executable(&path, "#!/bin/sh\ntest -f payload\n");
    run_executable(&path, None, None, &|| false).unwrap();
    acacia_fs::test_support::write_executable(&path, "#!/bin/sh\nexit 23\n");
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
    let path = directory.path().join("player");
    acacia_fs::test_support::write_executable(&path, "#!/bin/sh\nexit 0\n");
    assert!(run_executable(&path, Some(Duration::from_secs(1)), None, &|| false).is_err());
    acacia_fs::test_support::write_executable(&path, "#!/bin/sh\nexec sleep 30\n");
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

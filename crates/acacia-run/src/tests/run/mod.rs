use super::*;

#[test]
fn smoke_duration_rejects_zero_seconds() {
    assert_eq!(smoke_duration(None).unwrap(), None);
    assert_eq!(smoke_duration(Some(3)).unwrap(), Some(Duration::from_secs(3)));
    assert!(matches!(smoke_duration(Some(0)), Err(RunError::ZeroSmokeDuration)));
}

#[test]
fn server_run_accepts_only_host_compatible_desktop_targets() {
    let host = TargetPlatform::detect_host();
    assert_eq!(server_target_runs_on_host(host), host.is_native_host());
    assert!(!server_target_runs_on_host(TargetPlatform::Android));
    assert!(!server_target_runs_on_host(TargetPlatform::Ios));
    assert!(!server_target_runs_on_host(TargetPlatform::Web));
}

#[test]
fn a_server_run_refuses_a_target_it_cannot_run_before_it_builds() {
    let project = tempfile::tempdir().unwrap();
    let run =
        |target| cmd_run_server(project.path(), BuildProfile::Dev, target, EnvOverrides::default(), None).unwrap_err();
    assert!(matches!(
        run(TargetPlatform::Web),
        RunError::ServerUnsupportedTarget {
            target: TargetPlatform::Web
        }
    ));
    let foreign = [TargetPlatform::Windows, TargetPlatform::MacOS]
        .into_iter()
        .find(|target| !target.is_native_host())
        .expect("a desktop server target this host cannot run");
    assert!(matches!(
        run(foreign),
        RunError::ServerHostMismatch { target, .. } if target == foreign
    ));
}

#[test]
fn simctl_device_parser_reads_booted_and_shutdown_devices() {
    let devices = parse_simctl_devices(
        r#"
== Devices ==
-- iOS 19.0 --
    iPhone 16 Pro (11111111-2222-3333-4444-555555555555) (Booted)
    iPad Air 13-inch (66666666-7777-8888-9999-AAAAAAAAAAAA) (Shutdown)
     (99999999-0000-0000-0000-000000000000) (Booted)
    Missing Udid () (Booted)
"#,
    );

    assert_eq!(
        devices,
        vec![
            SimctlDevice {
                name: "iPhone 16 Pro".to_string(),
                udid: "11111111-2222-3333-4444-555555555555".to_string(),
                state: "Booted".to_string(),
            },
            SimctlDevice {
                name: "iPad Air 13-inch".to_string(),
                udid: "66666666-7777-8888-9999-AAAAAAAAAAAA".to_string(),
                state: "Shutdown".to_string(),
            },
        ]
    );
}

#[test]
fn cmd_run_rejects_web_only_flags_on_non_web_targets() {
    let missing = Path::new("/nonexistent-acacia-run-project");
    let err_port = cmd_run(
        missing,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        None,
        Some(8080),
        true,
        None,
    )
    .unwrap_err();
    assert!(matches!(err_port, RunError::WebOnlyFlags));

    let err_no_open = cmd_run(
        missing,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        None,
        None,
        false,
        None,
    )
    .unwrap_err();
    assert!(matches!(err_no_open, RunError::WebOnlyFlags));
}

#[test]
fn run_server_executable_requires_staged_file_and_checks_exit_status() {
    #[cfg(unix)]
    let _guard = lock_script_spawn_test();
    let temp = tempfile::tempdir().unwrap();
    let err = run_server_executable(&temp.path().join("missing-server"), None).unwrap_err();
    assert!(matches!(err, RunError::ServerExecutableNotStaged { .. }));

    #[cfg(unix)]
    {
        let ok_bin = write_unix_script(temp.path(), "server-ok", "test -n \"$ACACIA_INSPECT_TOKEN\"");
        run_server_executable(&ok_bin, Some("127.0.0.1:0")).unwrap();

        let fail_bin = write_unix_script(temp.path(), "server-fail", "exit 7");
        let err = run_server_executable(&fail_bin, None).unwrap_err();
        assert!(matches!(err, RunError::ServerNonZeroExit { status } if status.code() == Some(7)));
    }
}

#[test]
fn run_android_errors_on_missing_project() {
    let err = android::run_android(
        Path::new("/nonexistent-acacia-run-project"),
        BuildProfile::Dev,
        None,
        None,
    )
    .unwrap_err();
    let RunError::Build(acacia_build::BuildError::Assets(asset_err)) = err else {
        panic!("expected build asset error, got {err:?}");
    };
    assert!(matches!(
        *asset_err,
        acacia_build::error::AssetBuildError::ImportStore {
            write_fence_busy: false,
            ..
        }
    ));
    let io_source = std::error::Error::source(asset_err.as_ref())
        .and_then(std::error::Error::source)
        .and_then(|source| source.downcast_ref::<std::io::Error>())
        .expect("missing project root should expose io::Error source");
    assert_eq!(io_source.kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn resolve_java_home_never_returns_empty_path() {
    if std::env::var_os("ACACIA_TEST_JAVA_HOME_PROBE").is_some() {
        let resolved =
            android::resolve_java_home().expect("JAVA_HOME should resolve when set to an existing directory");
        assert!(!resolved.as_os_str().is_empty() && resolved.exists());
        return;
    }

    assert!(android::resolve_java_home().is_none_or(|path| !path.as_os_str().is_empty() && path.exists()));
    let temp = tempfile::tempdir().unwrap();
    let exe = std::env::current_exe().unwrap();
    let output = std::process::Command::new(exe)
        .arg("--exact")
        .arg("run::tests::resolve_java_home_never_returns_empty_path")
        .env("ACACIA_TEST_JAVA_HOME_PROBE", "1")
        .env("JAVA_HOME", temp.path())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[cfg(unix)]
pub(crate) fn lock_script_spawn_test() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(unix)]
pub(crate) fn write_unix_script(dir: &Path, name: &str, body: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[cfg(unix)]
#[test]
fn android_adb_helpers_handle_devices_launch_pidof_and_smoke() {
    let _guard = lock_script_spawn_test();
    let temp = tempfile::tempdir().unwrap();

    let no_devices = write_unix_script(
        temp.path(),
        "adb-none",
        "printf 'List of devices attached\\nemulator-5554\\toffline\\n'",
    );
    assert!(matches!(
        android::select_device(&no_devices),
        Err(RunError::NoAndroidDevice)
    ));

    let one_device = write_unix_script(
        temp.path(),
        "adb-one",
        "printf 'List of devices attached\\nserial-1\\tdevice\\n'",
    );
    assert_eq!(android::select_device(&one_device).unwrap(), None);

    let two_devices = write_unix_script(
        temp.path(),
        "adb-two",
        "printf 'List of devices attached\\nserial-1\\tdevice\\nserial-2\\tdevice\\n'",
    );
    assert_eq!(
        android::select_device(&two_devices).unwrap(),
        Some("serial-1".to_string())
    );

    let launch_ok = write_unix_script(temp.path(), "adb-launch-ok", "printf 'Status: ok\\n'");
    android::adb_launch(&launch_ok, None, "com.acacia.test").unwrap();

    let launch_fail = write_unix_script(temp.path(), "adb-launch-fail", "exit 1");
    assert!(matches!(
        android::adb_launch(&launch_fail, Some("serial-1"), "com.acacia.test"),
        Err(RunError::AndroidLaunchFailed { .. })
    ));

    let pid_alive = write_unix_script(temp.path(), "adb-pid-alive", "printf '4321\\n'");
    assert!(android::adb_pidof(&pid_alive, None, "com.acacia.test").unwrap());

    let pid_empty = write_unix_script(temp.path(), "adb-pid-empty", "exit 0");
    assert!(!android::adb_pidof(&pid_empty, None, "com.acacia.test").unwrap());

    let smoke_dead = write_unix_script(
        temp.path(),
        "adb-smoke-dead",
        "if [ \"$1\" = logcat ]; then printf 'log\\n'; exit 0; fi\nif [ \"$2\" = pidof ]; then exit 1; fi\nexit 0",
    );
    assert!(matches!(
        android::android_smoke(&smoke_dead, None, "com.acacia.test", Duration::from_millis(1)),
        Err(RunError::AndroidSmokeNotRunning { .. })
    ));

    let smoke_alive = write_unix_script(
        temp.path(),
        "adb-smoke-alive",
        "if [ \"$2\" = pidof ]; then printf '777\\n'; fi\nexit 0",
    );
    android::android_smoke(&smoke_alive, None, "com.acacia.test", Duration::from_millis(1)).unwrap();

    let push_fail = write_unix_script(temp.path(), "adb-push-fail", "exit 1");
    assert!(matches!(
        android::adb_push_inspect_env(&push_fail, None, "com.acacia.test", 9001, "deadbeef"),
        Err(RunError::AdbNonZeroExit { .. })
    ));

    let push_ok = write_unix_script(
        temp.path(),
        "adb-push-ok",
        "test \"$1\" = -s && test \"$2\" = serial-1 && test \"$3\" = shell && test \"$5\" = com.acacia.test",
    );
    android::adb_push_inspect_env(&push_ok, Some("serial-1"), "com.acacia.test", 9001, "deadbeef").unwrap();
}

#[cfg(unix)]
#[test]
fn ios_helpers_report_failures_and_launch_env() {
    let _guard = lock_script_spawn_test();
    let temp = tempfile::tempdir().unwrap();
    let ios_project = temp.path().join("proj");
    std::fs::create_dir_all(&ios_project).unwrap();

    let xcodebuild_fail = write_unix_script(temp.path(), "xcodebuild-fail", "exit 1");
    assert!(matches!(
        ios::build_ios_simulator_app_with(&xcodebuild_fail, &ios_project, "Game"),
        Err(RunError::XcodebuildNonZeroExit { .. })
    ));

    let app_dir = ios_project.join("build/Debug-iphonesimulator/Game.app");
    assert!(ios::build_ios_simulator_app(&ios_project, "Game").is_err());
    let xcodebuild_ok = write_unix_script(
        temp.path(),
        "xcodebuild-ok",
        &format!(
            "mkdir -p \"{dir}\" && touch \"{dir}/Info.plist\"",
            dir = app_dir.display()
        ),
    );
    let app = ios::build_ios_simulator_app_with(&xcodebuild_ok, &ios_project, "Game").unwrap();
    assert!(app.ends_with("Game.app"));

    let xcrun_fail = write_unix_script(temp.path(), "xcrun-fail", "echo 'launch denied' >&2; exit 1");
    assert!(matches!(
        ios::simctl_list_devices(&xcrun_fail, &["devices", "available"]),
        Err(RunError::XcrunNonZeroExit { .. })
    ));
    assert!(matches!(
        ios::simctl_install(&xcrun_fail, "UDID", &app),
        Err(RunError::XcrunNonZeroExit { .. })
    ));
    assert!(matches!(
        ios::simctl_launch(&xcrun_fail, "UDID", "com.acacia.game", None),
        Err(RunError::XcrunNonZeroExit { .. })
    ));
    assert!(matches!(
        ios::simctl_log_show(&xcrun_fail, "UDID", "Game"),
        Err(RunError::XcrunNonZeroExit { .. })
    ));

    let xcrun_list_ok = write_unix_script(temp.path(), "xcrun-list-ok", "printf 'iPhone 16\\n'");
    assert_eq!(
        ios::simctl_list_devices(&xcrun_list_ok, &["devices", "available"])
            .unwrap()
            .trim(),
        "iPhone 16"
    );

    let xcrun_ok = write_unix_script(
        temp.path(),
        "xcrun-ok",
        "test -n \"$SIMCTL_CHILD_ACACIA_INSPECT_TOKEN\"",
    );
    let xcrun_install_ok = write_unix_script(temp.path(), "xcrun-install-ok", "exit 0");
    ios::simctl_install(&xcrun_install_ok, "UDID", &app).unwrap();
    let xcrun_log_ok = write_unix_script(temp.path(), "xcrun-log-ok", "printf 'sim-line\\n'");
    assert_eq!(
        ios::simctl_log_show(&xcrun_log_ok, "UDID", "Game").unwrap().trim(),
        "sim-line"
    );
    let inspect = RunInspectConfig {
        listen_addr: "127.0.0.1:0".parse().unwrap(),
        token: InspectToken::generate(),
    };
    ios::simctl_launch(&xcrun_ok, "UDID", "com.acacia.game", Some(&inspect)).unwrap();
}

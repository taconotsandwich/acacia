use std::collections::BTreeMap;

use super::*;

#[cfg(unix)]
mod server;

/// The launch values in the query of `address`, read by the rules by which
/// `acacia-runtime` reads those of a page.
pub(super) fn page_launch_values(address: &str) -> BTreeMap<String, String> {
    let (_, query) = address.split_once('?').expect("the address has a query");
    query
        .split('&')
        .map(|parameter| {
            let (key, value) = parameter.split_once('=').expect("a parameter has a value");
            let mut bytes = Vec::new();
            let mut encoded = value.bytes();
            while let Some(byte) = encoded.next() {
                bytes.push(match byte {
                    b'%' => {
                        let digits: Vec<u8> = encoded.by_ref().take(2).collect();
                        u8::from_str_radix(std::str::from_utf8(&digits).unwrap(), 16).unwrap()
                    }
                    b'+' => b' ',
                    byte => byte,
                });
            }
            (key.to_owned(), String::from_utf8(bytes).unwrap())
        })
        .collect()
}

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
fn a_run_folder_names_the_bundle_of_each_role_and_target_apart() {
    let project = tempfile::tempdir().unwrap();
    let folder = RunFolder::new(project.path());
    let mut names = Vec::new();
    for role in [RuntimeRole::Client, RuntimeRole::Server] {
        for target in [
            TargetPlatform::Windows,
            TargetPlatform::Linux,
            TargetPlatform::SteamOS,
            TargetPlatform::Fedora,
            TargetPlatform::Ubuntu,
            TargetPlatform::MacOS,
            TargetPlatform::Android,
            TargetPlatform::Ios,
            TargetPlatform::IosSimulator,
            TargetPlatform::Web,
            TargetPlatform::Bare,
        ] {
            let bundle_dir = folder.bundle_dir(role, target).unwrap();
            let run = bundle_dir.parent().unwrap();
            assert_eq!(run.parent().unwrap(), project.path().join("builds/runs"));
            names.push(bundle_dir.file_name().unwrap().to_str().unwrap().to_owned());
        }
    }
    assert_eq!(names[6..9], ["client-android", "client-ios", "client-ios-sim"]);
    assert_eq!(names[11], "server-windows");
    let apart: std::collections::BTreeSet<_> = names.iter().collect();
    assert_eq!(apart.len(), 22, "{names:?}");
}

#[test]
fn a_server_run_refuses_a_target_it_cannot_run_before_it_builds() {
    let project = tempfile::tempdir().unwrap();
    let run = |target| {
        cmd_run_server(
            project.path(),
            BuildProfile::Dev,
            target,
            EnvOverrides::default(),
            None,
            Arc::default(),
        )
        .unwrap_err()
    };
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
    for (web_port, open_browser) in [(Some(8080), true), (None, false)] {
        let options = RunOptions {
            smoke_seconds: None,
            web_port,
            open_browser,
            inspect: None,
            cancellation: Arc::default(),
        };
        let error = cmd_run(missing, BuildProfile::Dev, TargetPlatform::Linux, options).unwrap_err();
        assert!(matches!(error, RunError::WebOnlyFlags));
    }
}

#[test]
fn run_server_executable_requires_staged_file_and_checks_exit_status() {
    #[cfg(unix)]
    let _guard = lock_script_spawn_test();
    let temp = tempfile::tempdir().unwrap();
    let running = AtomicBool::new(false);
    let err = run_server_executable(&temp.path().join("missing-server"), None, &running).unwrap_err();
    assert!(matches!(err, RunError::ServerExecutableNotStaged { .. }));

    #[cfg(unix)]
    {
        let ok_bin = write_unix_script(temp.path(), "server-ok", "test -n \"$ACACIA_INSPECT_TOKEN\"");
        run_server_executable(&ok_bin, Some("127.0.0.1:0"), &running).unwrap();

        let fail_bin = write_unix_script(temp.path(), "server-fail", "exit 7");
        let err = run_server_executable(&fail_bin, None, &running).unwrap_err();
        assert!(matches!(err, RunError::ServerNonZeroExit { status } if status.code() == Some(7)));
    }
}

#[cfg(unix)]
#[test]
fn a_cancelled_run_lets_its_server_shut_down_and_kills_one_that_does_not() {
    let _guard = lock_script_spawn_test();
    let temp = tempfile::tempdir().unwrap();
    let cancelled = AtomicBool::new(true);

    let ending = write_unix_script(
        temp.path(),
        "server-ending",
        "trap 'sleep 0.3; touch saved; exit 0' TERM\ntouch started\nwhile :; do sleep 0.02; done",
    );
    let server = RunningProcess::spawn(Command::new(ending).current_dir(temp.path())).unwrap();
    wait_until(|| temp.path().join("started").exists());
    assert!(matches!(
        wait_for_server(server, &cancelled, Duration::from_secs(60)),
        Err(RunError::Interrupted)
    ));
    assert!(temp.path().join("saved").exists());

    let hanging = write_unix_script(temp.path(), "server-hanging", "trap '' TERM\nexec sleep 60");
    let started = Instant::now();
    let server = RunningProcess::spawn(&mut Command::new(hanging)).unwrap();
    assert!(matches!(
        wait_for_server(server, &cancelled, Duration::from_millis(50)),
        Err(RunError::Interrupted)
    ));
    assert!(started.elapsed() < Duration::from_secs(30));
}

#[cfg(target_os = "linux")]
#[test]
fn dropping_a_running_process_terminates_and_reaps_it() {
    let _guard = lock_script_spawn_test();
    let mut command = Command::new("sleep");
    command.arg("30");
    let process = RunningProcess::spawn(&mut command).unwrap();
    let pid = process.child.id();
    drop(process);

    let still_present = Path::new(&format!("/proc/{pid}")).exists();
    if still_present {
        let _ = Command::new("kill").arg("-KILL").arg(pid.to_string()).status();
    }
    assert!(!still_present, "dropping a RunningProcess must terminate and reap it");
}

#[cfg(unix)]
#[test]
fn a_running_process_ends_with_its_descendants_and_keeps_its_status() {
    let _guard = lock_script_spawn_test();
    let temp = tempfile::tempdir().unwrap();
    let script = write_unix_script(
        temp.path(),
        "parent",
        "sleep 30 &\necho $! > descendant.pending\nmv descendant.pending descendant\n\
         while [ ! -e leave ]; do sleep 0.02; done\nexit 3",
    );
    let mut command = Command::new(script);
    command.current_dir(temp.path());
    let mut process = RunningProcess::spawn(&mut command).unwrap();
    let descendant = temp.path().join("descendant");
    wait_until(|| descendant.exists());
    assert!(process.exit_status().unwrap().is_none());

    std::fs::write(temp.path().join("leave"), "").unwrap();
    let mut status = None;
    wait_until(|| {
        status = process.exit_status().unwrap();
        status.is_some()
    });

    assert_eq!(status.unwrap().code(), Some(3));
    let descendant = std::fs::read_to_string(descendant).unwrap().trim().parse().unwrap();
    wait_until(|| !acacia_process_supervisor::process_is_running(descendant).unwrap());
}

#[test]
fn a_cancelled_run_builds_nothing() {
    let project = tempfile::tempdir().unwrap();
    let cancellation = Arc::new(AtomicBool::new(true));
    let error = build_client(
        project.path(),
        BuildProfile::Dev,
        TargetPlatform::detect_host(),
        None,
        &cancellation,
    )
    .unwrap_err();
    let BuildError::Process(process) = &error else {
        panic!("{error}");
    };
    assert_eq!(process.kind, acacia_process_supervisor::ProcessRunErrorKind::Canceled);
    assert_eq!(std::fs::read_dir(project.path()).unwrap().count(), 0);
}

#[test]
fn a_plan_run_refuses_what_it_cannot_run_before_it_builds() {
    let project = tempfile::tempdir().unwrap();
    let run = |target, plan, smoke_seconds, cancellation| {
        cmd_run_plan(
            project.path(),
            BuildProfile::Dev,
            target,
            plan,
            EnvOverrides::default(),
            smoke_seconds,
            cancellation,
        )
        .unwrap_err()
    };
    let host = TargetPlatform::detect_host();
    assert!(matches!(
        run(host, "clients", Some(0), Arc::default()),
        RunError::ZeroSmokeDuration
    ));
    assert!(matches!(
        run(host, "clients", None, Arc::default()),
        RunError::Manifest(acacia_project::manifest::ManifestError::NotFound(_))
    ));

    std::fs::write(
        project.path().join("plans.acaprj"),
        "[project]\n[engine.packages]\nenabled = []\n\
         [[plans.clients.instance]]\nname = 'client'\n\
         [[plans.servers.instance]]\nname = 'server'\nrole = 'server'\n",
    )
    .unwrap();
    assert!(matches!(
        run(host, "duel", None, Arc::default()),
        RunError::UnknownPlan { plan, existing } if plan == "duel" && existing == ["clients", "servers"]
    ));
    let foreign = [TargetPlatform::Windows, TargetPlatform::MacOS]
        .into_iter()
        .find(|target| !target.is_native_host())
        .expect("a desktop target this host cannot run");
    assert!(matches!(
        run(foreign, "clients", None, Arc::default()),
        RunError::DesktopHostMismatch { target, .. } if target == foreign
    ));
    assert!(matches!(
        run(foreign, "servers", None, Arc::default()),
        RunError::ServerHostMismatch { target, .. } if target == foreign
    ));
    for plan in ["clients", "servers"] {
        let error = run(host, plan, None, Arc::new(AtomicBool::new(true)));
        let RunError::Build(BuildError::Process(process)) = &error else {
            panic!("{error}");
        };
        assert_eq!(process.kind, acacia_process_supervisor::ProcessRunErrorKind::Canceled);
    }
}

/// An environment variable names the browser, so this process has to start with
/// it: the test runs itself again.
#[test]
fn a_plan_with_a_headless_page_is_refused_without_its_browser_before_it_builds() {
    const PROBE: &str = "ACACIA_TEST_PLAN_BROWSER_PROBE";
    const BROWSER: &str = "ACACIA_CHROME_FOR_TESTING_PATH";
    let project = tempfile::tempdir().unwrap();
    let Ok(refusal) = std::env::var(PROBE) else {
        #[cfg(unix)]
        let _guard = lock_script_spawn_test();
        for (browser, refusal) in [
            (None, "is not set; install Chrome for Testing "),
            (
                Some(project.path().join("missing")),
                "does not name Chrome for Testing ",
            ),
        ] {
            let mut again = Command::new(std::env::current_exe().unwrap());
            again
                .arg("--exact")
                .arg("run::tests::a_plan_with_a_headless_page_is_refused_without_its_browser_before_it_builds")
                .env(PROBE, refusal)
                .env_remove(BROWSER)
                .envs(browser.map(|browser| (BROWSER, browser)));
            let output = again.output().unwrap();
            let text = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success() && text.contains("1 passed"), "{text}");
        }
        return;
    };
    std::fs::write(
        project.path().join("plans.acaprj"),
        "[project]\n[engine.packages]\nenabled = []\n\
         [[plans.headless.instance]]\nname = 'client'\n\
         [[plans.headless.instance]]\nname = 'bot'\ntarget = 'web'\nview = 'headless'\n\
         [[plans.window.instance]]\nname = 'browser'\ntarget = 'web'\n",
    )
    .unwrap();
    // The build of a cancelled run is the first to notice.
    let run = |plan| {
        cmd_run_plan(
            project.path(),
            BuildProfile::Dev,
            TargetPlatform::detect_host(),
            plan,
            EnvOverrides::default(),
            None,
            Arc::new(AtomicBool::new(true)),
        )
        .unwrap_err()
    };
    let error = run("headless");
    assert!(matches!(error, RunError::HeadlessBrowser(_)), "{error}");
    assert!(
        error.to_string().starts_with(&format!("{BROWSER} {refusal}")),
        "{error}"
    );
    let error = run("window");
    assert!(matches!(error, RunError::Build(BuildError::Process(_))), "{error}");
}

#[test]
fn a_launched_app_keeps_running_until_its_time_is_over_or_the_run_is_cancelled() {
    let started = Instant::now();
    keep_running(Duration::from_millis(150), &AtomicBool::new(false)).unwrap();
    assert!(started.elapsed() >= Duration::from_millis(150));
    assert!(matches!(
        keep_running(Duration::from_secs(60), &AtomicBool::new(true)),
        Err(RunError::Interrupted)
    ));
    assert!(started.elapsed() < Duration::from_secs(30));
}

#[test]
fn run_android_errors_on_missing_project() {
    let err = android::run_android(
        Path::new("/nonexistent-acacia-run-project"),
        BuildProfile::Dev,
        None,
        None,
        &Arc::default(),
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
    #[cfg(unix)]
    let _guard = lock_script_spawn_test();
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

/// Held by every test that starts a process, and by those that cannot run
/// beside one. Until its `exec`, a child holds a copy of each descriptor this
/// process has open, so a closed listener still accepts connections.
#[cfg(unix)]
pub(crate) fn lock_script_spawn_test() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(unix)]
pub(crate) fn wait_until(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !condition() {
        assert!(Instant::now() < deadline, "the condition never came true");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(unix)]
pub(crate) fn write_unix_script(dir: &Path, name: &str, body: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    acacia_process_supervisor::write_executable(&path, format!("#!/bin/sh\n{body}\n").as_bytes()).unwrap();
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
        android::android_smoke(
            &smoke_dead,
            None,
            "com.acacia.test",
            Duration::from_millis(1),
            &AtomicBool::new(false)
        ),
        Err(RunError::AndroidSmokeNotRunning { .. })
    ));

    let smoke_alive = write_unix_script(
        temp.path(),
        "adb-smoke-alive",
        "if [ \"$2\" = pidof ]; then printf '777\\n'; fi\nexit 0",
    );
    android::android_smoke(
        &smoke_alive,
        None,
        "com.acacia.test",
        Duration::from_millis(1),
        &AtomicBool::new(false),
    )
    .unwrap();

    let push_fail = write_unix_script(temp.path(), "adb-push-fail", "exit 1");
    assert!(matches!(
        android::adb_push_launch_file(&push_fail, None, "com.acacia.test", 9001, "deadbeef"),
        Err(RunError::AdbNonZeroExit { .. })
    ));

    let push_ok = write_unix_script(
        temp.path(),
        "adb-push-ok",
        "test \"$1\" = -s && test \"$2\" = serial-1 && test \"$3\" = shell && test \"$5\" = com.acacia.test || exit 1\n\
         cd \"$(dirname \"$0\")\" && shift 5 && exec \"$@\"",
    );
    android::adb_push_launch_file(&push_ok, Some("serial-1"), "com.acacia.test", 9001, "deadbeef").unwrap();
    assert_eq!(
        std::fs::read_to_string(temp.path().join("files/acacia_launch.txt")).unwrap(),
        "inspect.listen=127.0.0.1:9001\ninspect.token=deadbeef\n"
    );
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

use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};

#[test]
fn misuse_exits_two() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let apk = root.join("sample.apk");
    fs::write(&apk, b"apk").unwrap();

    for args in [
        &[][..],
        &[OsStr::new("unknown")][..],
        &[OsStr::new("android"), OsStr::new("--apk"), apk.as_os_str()][..],
        &[
            OsStr::new("android"),
            OsStr::new("--apk"),
            root.join("missing.apk").as_os_str(),
            OsStr::new("--package"),
            OsStr::new("com.acacia.sample"),
        ][..],
        &[
            OsStr::new("android"),
            OsStr::new("--apk"),
            apk.as_os_str(),
            OsStr::new("--package"),
            OsStr::new("com.acacia.sample"),
            OsStr::new("--verbose"),
        ][..],
    ] {
        let output = run_runner(root, args, &[]);
        assert_eq!(output.status.code(), Some(2), "stderr: {}", stderr(&output));
    }
}

#[cfg(unix)]
#[test]
fn android_launches_observes_logs_across_polls_and_uninstalls() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let tools = install_fake_tools(root);
    let apk = root.join("app-debug.apk");
    fs::write(&apk, b"apk bytes").unwrap();
    let log_out = root.join("out/android.log");
    let path_env = prepend_path(&tools);

    let output = run_runner(
        root,
        &[
            OsStr::new("android"),
            OsStr::new("--apk"),
            apk.as_os_str(),
            OsStr::new("--package"),
            OsStr::new("com.acacia.sample_2d_minimal"),
            OsStr::new("--device"),
            OsStr::new("fixture-android-1"),
            OsStr::new("--timeout-secs"),
            OsStr::new("10"),
            OsStr::new("--log-out"),
            log_out.as_os_str(),
        ],
        &[
            ("PATH", path_env.as_os_str()),
            ("FAKE_DEVICE_STATE", root.as_os_str()),
            ("FAKE_ANDROID_MODE", OsStr::new("delayed-boot")),
        ],
    );
    assert!(
        output.status.success(),
        "status={:?}\nstdout={}\nstderr={}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        stderr(&output)
    );
    let captured = fs::read_to_string(&log_out).unwrap();
    assert!(
        captured.contains("starting Acacia project 'sample-2d-minimal'"),
        "{captured}"
    );
    assert!(captured.contains("graphics backend: wgpu on Vulkan"), "{captured}");
    assert!(
        captured.contains("loaded startup node data/worlds/main.bin"),
        "{captured}"
    );
    assert!(!root.join("android-installed").exists());
    assert!(root.join("android-force-stopped").exists());
    assert!(root.join("android-uninstalled").exists());
}

#[cfg(unix)]
#[test]
fn android_install_failure_surfaces_adb_output_and_leaves_clean_state() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let tools = install_fake_tools(root);
    let apk = root.join("app-debug.apk");
    fs::write(&apk, b"apk bytes").unwrap();
    let path_env = prepend_path(&tools);

    let output = run_runner(
        root,
        &[
            OsStr::new("android"),
            OsStr::new("--apk"),
            apk.as_os_str(),
            OsStr::new("--package"),
            OsStr::new("com.acacia.sample_2d_minimal"),
            OsStr::new("--device"),
            OsStr::new("fixture-android-1"),
        ],
        &[
            ("PATH", path_env.as_os_str()),
            ("FAKE_DEVICE_STATE", root.as_os_str()),
            ("FAKE_ANDROID_MODE", OsStr::new("install-failure")),
        ],
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("INSTALL_FAILED_INSUFFICIENT_STORAGE"),
        "{}",
        stderr(&output)
    );
    assert!(root.join("android-uninstalled").exists());
}

#[cfg(unix)]
#[test]
fn android_early_crash_fails_promptly_and_cleans_up() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let tools = install_fake_tools(root);
    let apk = root.join("app-debug.apk");
    fs::write(&apk, b"apk bytes").unwrap();
    let path_env = prepend_path(&tools);

    let output = run_runner(
        root,
        &[
            OsStr::new("android"),
            OsStr::new("--apk"),
            apk.as_os_str(),
            OsStr::new("--package"),
            OsStr::new("com.acacia.sample_2d_minimal"),
            OsStr::new("--device"),
            OsStr::new("fixture-android-1"),
            OsStr::new("--timeout-secs"),
            OsStr::new("30"),
        ],
        &[
            ("PATH", path_env.as_os_str()),
            ("FAKE_DEVICE_STATE", root.as_os_str()),
            ("FAKE_ANDROID_MODE", OsStr::new("fatal-crash")),
        ],
    );
    assert_eq!(output.status.code(), Some(1));
    let err = stderr(&output);
    assert!(err.contains("FATAL EXCEPTION"), "{err}");
    assert!(root.join("android-uninstalled").exists());
}

#[cfg(unix)]
#[test]
fn android_missing_logs_times_out_writes_captured_logs_and_cleans_up() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let tools = install_fake_tools(root);
    let apk = root.join("app-debug.apk");
    fs::write(&apk, b"apk bytes").unwrap();
    let log_out = root.join("out/android-timeout.log");
    let path_env = prepend_path(&tools);

    let output = run_runner(
        root,
        &[
            OsStr::new("android"),
            OsStr::new("--apk"),
            apk.as_os_str(),
            OsStr::new("--package"),
            OsStr::new("com.acacia.sample_2d_minimal"),
            OsStr::new("--device"),
            OsStr::new("fixture-android-1"),
            OsStr::new("--timeout-secs"),
            OsStr::new("1"),
            OsStr::new("--log-out"),
            log_out.as_os_str(),
        ],
        &[
            ("PATH", path_env.as_os_str()),
            ("FAKE_DEVICE_STATE", root.as_os_str()),
            ("FAKE_ANDROID_MODE", OsStr::new("never-renders")),
        ],
    );
    assert_eq!(output.status.code(), Some(1));
    let err = stderr(&output);
    assert!(err.contains("timed out waiting for Android logs"), "{err}");
    assert!(err.contains("loaded startup node"), "{err}");
    assert!(
        fs::read_to_string(&log_out)
            .unwrap()
            .contains("starting Acacia project")
    );
    assert!(root.join("android-uninstalled").exists());
}

#[cfg(unix)]
#[test]
fn ios_sim_boots_launches_observes_logs_and_cleans_up() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let tools = install_fake_tools(root);
    let app = root.join("sample-2d-minimal.app");
    fs::create_dir(&app).unwrap();
    fs::write(app.join("Info.plist"), b"<plist/>").unwrap();
    let log_out = root.join("out/ios.log");
    let path_env = prepend_path(&tools);

    let output = run_runner(
        root,
        &[
            OsStr::new("ios-sim"),
            OsStr::new("--app"),
            app.as_os_str(),
            OsStr::new("--bundle-id"),
            OsStr::new("com.acacia.sample-2d-minimal"),
            OsStr::new("--app-name"),
            OsStr::new("sample-2d-minimal"),
            OsStr::new("--device"),
            OsStr::new("SIM-UDID-1"),
            OsStr::new("--timeout-secs"),
            OsStr::new("10"),
            OsStr::new("--log-out"),
            log_out.as_os_str(),
        ],
        &[
            ("PATH", path_env.as_os_str()),
            ("FAKE_DEVICE_STATE", root.as_os_str()),
            ("FAKE_IOS_MODE", OsStr::new("boot-and-render")),
        ],
    );
    assert!(
        output.status.success(),
        "status={:?}\nstdout={}\nstderr={}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        stderr(&output)
    );
    let captured = fs::read_to_string(&log_out).unwrap();
    assert!(captured.contains("frame schedule complete"), "{captured}");
    assert!(captured.contains("renders=1"), "{captured}");
    assert_eq!(
        fs::read_to_string(root.join("ios-rust-log")).unwrap().trim(),
        "info,acacia_winit::frame=trace"
    );
    assert!(root.join("ios-terminated").exists());
    assert!(root.join("ios-uninstalled").exists());
    assert!(root.join("ios-shutdown").exists());
}

#[cfg(unix)]
fn install_fake_tools(root: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;

    let tools = root.join("tools");
    fs::create_dir(&tools).unwrap();

    let adb = tools.join("adb");
    fs::write(
        &adb,
        r#"#!/bin/sh
set -eu
if [ "$1" = "devices" ]; then
    printf 'List of devices attached\nfixture-android-1\tdevice\n'
    exit 0
fi
[ "$1" = "-s" ] || exit 2
shift 2
case "$1" in
logcat)
    case "${2:-}" in
    -c) : > "$FAKE_DEVICE_STATE/logcat-polls" ;;
    -d)
        printf 'poll\n' >> "$FAKE_DEVICE_STATE/logcat-polls"
        count=$(wc -l < "$FAKE_DEVICE_STATE/logcat-polls")
        case "${FAKE_ANDROID_MODE:-}" in
        delayed-boot)
            printf 'I/acacia: starting Acacia project '\''sample-2d-minimal'\''\n'
            if [ "$count" -ge 2 ]; then
                printf 'I/acacia: graphics backend: wgpu on Vulkan\n'
                printf 'I/acacia: loaded startup node data/worlds/main.bin from assets/worlds/main.acacia\n'
                printf 'I/ActivityTaskManager: Displayed %s for +42ms\n' \
                    'com.acacia.sample_2d_minimal/android.app.NativeActivity'
            fi
            ;;
        fatal-crash)
            printf 'E/AndroidRuntime: FATAL EXCEPTION: main\n'
            printf 'E/AndroidRuntime: Process: com.acacia.sample_2d_minimal, PID: 1234\n'
            ;;
        never-renders)
            printf 'I/acacia: starting Acacia project '\''sample-2d-minimal'\''\n'
            ;;
        esac
        ;;
    esac
    ;;
install)
    if [ "${FAKE_ANDROID_MODE:-}" = "install-failure" ]; then
        printf 'adb: failed to install: Failure [INSTALL_FAILED_INSUFFICIENT_STORAGE]\n' >&2
        exit 1
    fi
    touch "$FAKE_DEVICE_STATE/android-installed"
    ;;
uninstall)
    rm -f "$FAKE_DEVICE_STATE/android-installed"
    touch "$FAKE_DEVICE_STATE/android-uninstalled"
    ;;
shell)
    shift
    case "${1:-}" in
    am)
        case "${2:-}" in
        start) printf 'Status: ok\nActivity: com.acacia.sample_2d_minimal/android.app.NativeActivity\n' ;;
        force-stop) touch "$FAKE_DEVICE_STATE/android-force-stopped" ;;
        esac
        ;;
    pidof)
        printf '1234\n'
        ;;
    *) exit 2 ;;
    esac
    ;;
*) exit 2 ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&adb, fs::Permissions::from_mode(0o755)).unwrap();

    let xcrun = tools.join("xcrun");
    fs::write(
        &xcrun,
        r#"#!/bin/sh
set -eu
[ "$1" = "simctl" ] || exit 2
shift
case "$1" in
list)
    if [ -e "$FAKE_DEVICE_STATE/ios-booted" ]; then state=Booted; else state=Shutdown; fi
    printf '{"devices":{"ios":[{"udid":"SIM-UDID-1","state":"%s","isAvailable":true}]}}\n' "$state"
    ;;
boot) touch "$FAKE_DEVICE_STATE/ios-booted" ;;
bootstatus) exit 0 ;;
install) touch "$FAKE_DEVICE_STATE/ios-installed" ;;
launch)
    stdout_path=""
    stderr_path=""
    for arg in "$@"; do
        case "$arg" in
        --stdout=*) stdout_path="${arg#--stdout=}" ;;
        --stderr=*) stderr_path="${arg#--stderr=}" ;;
        esac
    done
    printf '%s\n' "${SIMCTL_CHILD_RUST_LOG:-}" > "$FAKE_DEVICE_STATE/ios-rust-log"
    cat > "$stdout_path" <<'EOF'
INFO starting Acacia project 'sample-2d-minimal'
INFO graphics backend: native Metal
INFO loaded startup node data/worlds/main.bin from assets/worlds/main.acacia
TRACE acacia_winit::frame: frame schedule complete renders=1
EOF
    : > "$stderr_path"
    printf 'com.acacia.sample-2d-minimal: 4321\n'
    ;;
terminate) touch "$FAKE_DEVICE_STATE/ios-terminated" ;;
uninstall)
    rm -f "$FAKE_DEVICE_STATE/ios-installed"
    touch "$FAKE_DEVICE_STATE/ios-uninstalled"
    ;;
shutdown)
    rm -f "$FAKE_DEVICE_STATE/ios-booted"
    touch "$FAKE_DEVICE_STATE/ios-shutdown"
    ;;
*) exit 2 ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&xcrun, fs::Permissions::from_mode(0o755)).unwrap();

    tools
}

#[cfg(unix)]
fn prepend_path(dir: &Path) -> std::ffi::OsString {
    let mut paths = vec![dir.to_path_buf()];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
    std::env::join_paths(paths).unwrap()
}

fn run_runner(root: &Path, arguments: &[&OsStr], environment: &[(&str, &OsStr)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_acacia-target-device-runner"));
    command
        .current_dir(root)
        .stdin(Stdio::null())
        .args(arguments)
        .envs(environment.iter().copied());
    acacia_process_supervisor::run_captured(
        &mut command,
        "acacia-target-device-runner",
        Some(Instant::now() + Duration::from_secs(60)),
        &|| false,
    )
    .unwrap_or_else(|error| panic!("{error}"))
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

use std::{
    fs,
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

use super::{export_support, process::ProcessGuard, support};

const WAYLAND_START_TIMEOUT: Duration = Duration::from_secs(30);
const PLAYER_BOOT_TIMEOUT: Duration = Duration::from_secs(30);
const PLAYER_EXIT_TIMEOUT: Duration = Duration::from_secs(15);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

struct VirtualDesktopSession {
    _dbus: ProcessGuard,
    _kwin: ProcessGuard,
    runtime_dir: tempfile::TempDir,
    dbus_address: String,
    qdbus_bin: PathBuf,
}

impl VirtualDesktopSession {
    fn start(log_dir: &Path) -> Self {
        let runtime_dir = tempfile::tempdir().expect("private Wayland runtime directory");
        let bus_socket = runtime_dir.path().join("bus");
        let dbus_address = format!("unix:path={}", bus_socket.display());

        let mut dbus_command = Command::new("dbus-daemon");
        dbus_command.args(["--session", "--nopidfile", &format!("--address={dbus_address}")]);
        let mut dbus = ProcessGuard::spawn_command(
            dbus_command,
            Path::new("dbus-daemon"),
            log_dir,
            log_dir,
            "dbus-daemon",
            &[],
        );
        wait_until(WAYLAND_START_TIMEOUT, || {
            if let Some(status) = dbus.try_wait() {
                panic!("private dbus-daemon exited unexpectedly: {status}\n{}", dbus.logs());
            }
            bus_socket.exists()
        });

        let mut kwin_command = Command::new("kwin_wayland");
        kwin_command
            .args([
                "--virtual",
                "--socket",
                "wayland-0",
                "--width",
                "1280",
                "--height",
                "720",
                "--no-lockscreen",
                "--no-global-shortcuts",
                "--no-kactivities",
            ])
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("WAYLAND_SOCKET")
            .env("XDG_RUNTIME_DIR", runtime_dir.path())
            .env("DBUS_SESSION_BUS_ADDRESS", &dbus_address)
            .env("QT_FORCE_STDERR_LOGGING", "1");
        let mut kwin = ProcessGuard::spawn_command(
            kwin_command,
            Path::new("kwin_wayland"),
            log_dir,
            log_dir,
            "kwin-wayland",
            &[],
        );

        let wayland_socket = runtime_dir.path().join("wayland-0");
        let qdbus_bin = find_qdbus();
        wait_until(WAYLAND_START_TIMEOUT, || {
            if let Some(status) = kwin.try_wait() {
                panic!("virtual kwin_wayland exited unexpectedly: {status}\n{}", kwin.logs());
            }
            UnixStream::connect(&wayland_socket).is_ok()
                && Command::new(&qdbus_bin)
                    .env("DBUS_SESSION_BUS_ADDRESS", &dbus_address)
                    .args(["org.kde.KWin", "/Scripting"])
                    .output()
                    .is_ok_and(|output| output.status.success())
        });

        Self {
            _dbus: dbus,
            _kwin: kwin,
            runtime_dir,
            dbus_address,
            qdbus_bin,
        }
    }

    fn spawn_player(&self, executable: &Path, bundle_dir: &Path, log_dir: &Path) -> ProcessGuard {
        let mut command = Command::new(executable);
        command
            .env_remove("DISPLAY")
            .env_remove("XAUTHORITY")
            .env_remove("WAYLAND_SOCKET")
            .env("WAYLAND_DISPLAY", self.runtime_dir.path().join("wayland-0"))
            .env("XDG_RUNTIME_DIR", self.runtime_dir.path())
            .env("DBUS_SESSION_BUS_ADDRESS", &self.dbus_address)
            .env("RUST_LOG", "info,acacia_winit::frame=trace");
        ProcessGuard::spawn_command(command, executable, bundle_dir, log_dir, "linux-player", &[])
    }

    fn close_window(&self, title_fragment: &str) {
        let script_path = self.runtime_dir.path().join("close-window.js");
        let script = format!(
            "for (const w of workspace.windowList()) {{\n\
             if ((w.caption && w.caption.includes({title:?})) || String(w.resourceClass).includes({title:?})) {{\n\
               w.closeWindow();\n\
             }}\n\
             }}\n",
            title = title_fragment
        );
        fs::write(&script_path, script)
            .unwrap_or_else(|error| panic!("write KWin close script {}: {error}", script_path.display()));

        let load = Command::new(&self.qdbus_bin)
            .env("DBUS_SESSION_BUS_ADDRESS", &self.dbus_address)
            .args([
                "org.kde.KWin",
                "/Scripting",
                "org.kde.kwin.Scripting.loadScript",
                script_path.to_str().expect("UTF-8 KWin script path"),
                "acacia-close-export-test",
            ])
            .output()
            .expect("invoke qdbus loadScript");
        assert!(
            load.status.success(),
            "qdbus loadScript failed: {}\nstderr: {}",
            load.status,
            String::from_utf8_lossy(&load.stderr)
        );

        let start = Command::new(&self.qdbus_bin)
            .env("DBUS_SESSION_BUS_ADDRESS", &self.dbus_address)
            .args(["org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting.start"])
            .output()
            .expect("invoke qdbus Scripting.start");
        assert!(
            start.status.success(),
            "qdbus Scripting.start failed: {}\nstderr: {}",
            start.status,
            String::from_utf8_lossy(&start.stderr)
        );
    }
}

#[test]
#[ignore = "exports a desktop Linux game through the shipped CLI, launches it, and checks clean exit"]
fn linux_desktop_export_launches_and_exits_cleanly() {
    let Some(_gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };

    let workspace = support::workspace_root();
    let cargo_lock = export_support::CargoLockSnapshot::capture(&workspace);
    support::stage_import_worker_beside(Path::new(env!("CARGO_BIN_EXE_acacia")));

    let (staged, project) =
        export_support::stage_sample_2d("linux-cli-export", &["acacia-window", "acacia-platform-linux"]);
    acacia_gpu_test_support::play_project_on_linked_gpu(&project);

    let logs_dir = staged.path().join("logs");
    fs::create_dir_all(&logs_dir).expect("create linux export log directory");

    let _build_logs = export_support::run_acacia_build(&project, &["--target", "linux", "--profile", "dev"], &logs_dir);
    cargo_lock.assert_unchanged();

    let name = export_support::sample_project_name();
    let bundle_dir = project
        .join("builds")
        .join("x86_64-unknown-linux-gnu")
        .join("dev")
        .join("bundle")
        .join(name);
    let executable = bundle_dir.join(name);
    for required in [
        name,
        "launch.sh",
        "data/runtime.bin",
        "data/catalog.bin",
        "data/worlds/main.bin",
        "data/groups/default.group",
    ] {
        assert!(
            bundle_dir.join(required).is_file(),
            "missing exported Linux bundle file `{required}` under {}",
            bundle_dir.display()
        );
    }

    let desktop = VirtualDesktopSession::start(&logs_dir);
    let mut player = desktop.spawn_player(&executable, &bundle_dir, &logs_dir);

    wait_until(PLAYER_BOOT_TIMEOUT, || {
        if let Some(status) = player.try_wait() {
            panic!(
                "exported game exited before completing boot and draw: {status}\n{}",
                player.logs()
            );
        }
        let logs = player.logs();
        logs.contains("loaded startup node ")
            && logs.contains("from assets/worlds/main.acacia")
            && logs.contains("frame schedule complete")
            && logs.contains("renders=1")
    });

    desktop.close_window(name);

    let exit_status = player
        .wait_timeout(PLAYER_EXIT_TIMEOUT)
        .unwrap_or_else(|| panic!("exported game did not exit after window close\n{}", player.logs()));
    assert_eq!(
        exit_status.code(),
        Some(0),
        "exported game exited non-zero ({exit_status})\n{}",
        player.logs()
    );

    player.assert_no_surface_errors();
    let logs = player.logs();
    assert!(
        !logs.contains("failed to present surface frame"),
        "exported game logged a surface presentation error\n{logs}"
    );
    assert!(
        logs.contains(&format!("starting Acacia project '{name}'")),
        "missing project boot banner in player logs\n{logs}"
    );
    assert!(
        logs.contains("graphics backend:"),
        "missing graphics backend log\n{logs}"
    );
    assert!(
        logs.contains("loaded startup node ") && logs.contains("from assets/worlds/main.acacia"),
        "missing startup world log\n{logs}"
    );
    assert!(
        logs.contains("frame schedule complete") && logs.contains("renders=1"),
        "missing rendered frame schedule log\n{logs}"
    );
    cargo_lock.assert_unchanged();
}

fn find_qdbus() -> PathBuf {
    which::which("qdbus")
        .or_else(|_| which::which("qdbus-qt6"))
        .expect("qdbus or qdbus-qt6 must be installed to close KWin virtual windows cleanly")
}

fn wait_until(timeout: Duration, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + timeout;
    loop {
        if ready() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out after {timeout:?} waiting for condition"
        );
        thread::sleep(POLL_INTERVAL);
    }
}

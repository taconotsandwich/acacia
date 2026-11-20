use std::{
    os::unix::net::UnixStream,
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use super::process::ProcessGuard;

// Xvfb cannot present hardware Vulkan surfaces. One private compositor serves
// every client, independently of the caller's desktop and X authorization.
pub(super) struct Display {
    compositor: ProcessGuard,
    runtime: tempfile::TempDir,
}

impl Display {
    pub(super) fn start(log_dir: &Path) -> Self {
        let runtime = tempfile::tempdir().expect("private Wayland runtime directory");
        let mut command = Command::new("dbus-run-session");
        command
            .args([
                "--",
                "kwin_wayland",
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
            .env("XDG_RUNTIME_DIR", runtime.path())
            .env("QT_FORCE_STDERR_LOGGING", "1");
        let compositor = ProcessGuard::spawn_command(
            command,
            Path::new("kwin_wayland"),
            log_dir,
            log_dir,
            "display",
            &[],
        );
        let mut display = Self {
            compositor,
            runtime,
        };
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(status) = display.compositor.try_wait() {
                panic!(
                    "virtual compositor exited: {status}\n{}",
                    display.compositor.logs()
                );
            }
            if UnixStream::connect(display.socket()).is_ok() {
                return display;
            }
            assert!(
                Instant::now() < deadline,
                "virtual compositor did not open its socket\n{}",
                display.compositor.logs()
            );
            thread::sleep(Duration::from_millis(25));
        }
    }

    pub(super) fn socket(&self) -> std::path::PathBuf {
        self.runtime.path().join("wayland-0")
    }

    pub(super) fn spawn(
        &self,
        executable: &Path,
        working_dir: &Path,
        log_dir: &Path,
        log_name: &str,
        variables: &[(&str, String)],
    ) -> ProcessGuard {
        let mut command = Command::new(executable);
        command
            .env_remove("DISPLAY")
            .env_remove("XAUTHORITY")
            .env_remove("WAYLAND_SOCKET")
            .env("WAYLAND_DISPLAY", self.socket());
        ProcessGuard::spawn_command(
            command,
            executable,
            working_dir,
            log_dir,
            log_name,
            variables,
        )
    }
}

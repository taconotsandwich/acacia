use std::{
    ffi::OsString,
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

use wait_timeout::ChildExt;

use super::{process::ProcessGuard, support::wait_until};

const COMPOSITOR_START_TIMEOUT: Duration = Duration::from_secs(30);
const QUERY_TIMEOUT: Duration = Duration::from_secs(10);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

// Xvfb cannot present hardware Vulkan surfaces. One private compositor serves
// every client, independently of the caller's desktop and X authorization.
pub(super) struct Display {
    #[allow(dead_code, reason = "only desktop UI integration tests drive EIS input")]
    eis: Option<EisPointer>,
    compositor: ProcessGuard,
    _dbus: Option<ProcessGuard>,
    #[allow(dead_code, reason = "only desktop UI integration tests query KWin D-Bus")]
    dbus_address: Option<String>,
    #[allow(dead_code, reason = "only desktop UI integration tests invoke qdbus")]
    qdbus_bin: Option<PathBuf>,
    runtime: tempfile::TempDir,
}

impl Display {
    pub(super) fn start(log_dir: &Path) -> Self {
        let runtime = tempfile::tempdir().expect("private Wayland runtime directory");
        let mut command = Command::new("dbus-run-session");
        let wayland_args = [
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
        ];
        command
            .args(wayland_args)
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("WAYLAND_SOCKET")
            .env("XDG_RUNTIME_DIR", runtime.path())
            .env("QT_FORCE_STDERR_LOGGING", "1");
        let compositor =
            ProcessGuard::spawn_command(command, Path::new("kwin_wayland"), log_dir, log_dir, "display", &[]);
        let mut display = Self {
            eis: None,
            compositor,
            _dbus: None,
            dbus_address: None,
            qdbus_bin: None,
            runtime,
        };
        let socket = display.socket();
        wait_until(COMPOSITOR_START_TIMEOUT, POLL_INTERVAL, || {
            if let Some(status) = display.compositor.try_wait() {
                panic!("virtual compositor exited: {status}\n{}", display.compositor.logs());
            }
            UnixStream::connect(&socket).is_ok()
        });
        display
    }

    #[allow(
        dead_code,
        reason = "only desktop UI integration tests drive KWin scripting and EIS input"
    )]
    pub(super) fn start_with_bus(log_dir: &Path, width: u32, height: u32) -> Self {
        let runtime = tempfile::tempdir().expect("private Wayland runtime directory");
        let bus_socket = runtime.path().join("bus");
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
        wait_until(COMPOSITOR_START_TIMEOUT, POLL_INTERVAL, || {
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
                &width.to_string(),
                "--height",
                &height.to_string(),
                "--no-lockscreen",
                "--no-global-shortcuts",
                "--no-kactivities",
            ])
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("WAYLAND_SOCKET")
            .env("XDG_RUNTIME_DIR", runtime.path())
            .env("DBUS_SESSION_BUS_ADDRESS", &dbus_address)
            .env("QT_FORCE_STDERR_LOGGING", "1")
            .env("QT_LOGGING_RULES", "js.info=true;js.debug=true;qt.qml.console=true");
        let compositor = ProcessGuard::spawn_command(
            kwin_command,
            Path::new("kwin_wayland"),
            log_dir,
            log_dir,
            "kwin-wayland",
            &[],
        );
        let qdbus_bin = find_qdbus();
        let mut display = Self {
            eis: None,
            compositor,
            _dbus: Some(dbus),
            dbus_address: Some(dbus_address.clone()),
            qdbus_bin: Some(qdbus_bin.clone()),
            runtime,
        };
        let wayland_socket = display.socket();
        wait_until(COMPOSITOR_START_TIMEOUT, POLL_INTERVAL, || {
            if let Some(status) = display.compositor.try_wait() {
                panic!("virtual kwin_wayland exited: {status}\n{}", display.compositor.logs());
            }
            if UnixStream::connect(&wayland_socket).is_err() {
                return false;
            }
            Command::new(&qdbus_bin)
                .env("DBUS_SESSION_BUS_ADDRESS", &dbus_address)
                .args(["org.kde.KWin", "/Scripting"])
                .output()
                .is_ok_and(|output| output.status.success())
        });
        // Bind EIS pointer before launching clients so wl_seat exposes POINTER
        // from frame 0 and initial button presses cannot race get_pointer.
        display.eis = Some(EisPointer::start(
            &dbus_address,
            f64::from(width) * 0.5,
            f64::from(height) * 0.5,
        ));
        display
    }

    pub(super) fn socket(&self) -> PathBuf {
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
        self.spawn_with_args(executable, &[], working_dir, log_dir, log_name, variables)
    }

    pub(super) fn spawn_with_args(
        &self,
        executable: &Path,
        arguments: &[OsString],
        working_dir: &Path,
        log_dir: &Path,
        log_name: &str,
        variables: &[(&str, String)],
    ) -> ProcessGuard {
        let mut command = Command::new(executable);
        command
            .args(arguments)
            .env_remove("DISPLAY")
            .env_remove("XAUTHORITY")
            .env_remove("WAYLAND_SOCKET")
            .env("WAYLAND_DISPLAY", self.socket())
            .env("XDG_RUNTIME_DIR", self.runtime.path());
        if let Some(address) = &self.dbus_address {
            command.env("DBUS_SESSION_BUS_ADDRESS", address);
        }
        ProcessGuard::spawn_command(command, executable, working_dir, log_dir, log_name, variables)
    }

    #[allow(dead_code, reason = "only desktop UI integration tests query KWin client geometry")]
    pub(super) fn wait_window_client_geometry(&self, title_fragment: &str, min_width: f64) -> [f64; 4] {
        let mut found = None;
        wait_until(QUERY_TIMEOUT, POLL_INTERVAL, || {
            let marker = next_marker("ACACIA_WINDOW_GEOM");
            let script = format!(
                "for (const w of workspace.windowList()) {{\n\
                 const cap = w.caption ? String(w.caption) : '';\n\
                 const cls = w.resourceClass ? String(w.resourceClass) : '';\n\
                 if ((cap.includes({title:?}) || cls.includes({title:?})) && w.active \
                 && w.clientGeometry.width >= {min_width} && w.clientGeometry.height > 0) {{\n\
                   console.warn({marker:?} + w.clientGeometry.x + ',' + w.clientGeometry.y \
                   + ',' + w.clientGeometry.width + ',' + w.clientGeometry.height);\n\
                 }}\n\
                 }}\n",
                title = title_fragment,
                min_width = min_width,
                marker = marker
            );
            if let Some(line) = self.query_kwin_line(&marker, &script) {
                let parts: Vec<f64> = line
                    .split(',')
                    .filter_map(|part| part.trim().parse::<f64>().ok())
                    .collect();
                if parts.len() == 4 {
                    found = Some([parts[0], parts[1], parts[2], parts[3]]);
                    return true;
                }
            }
            false
        });
        found.expect("parsed KWin window client geometry")
    }

    #[allow(dead_code, reason = "only desktop UI integration tests inject real pointer drags")]
    pub(super) fn drag_pointer_abs(&mut self, title_fragment: &str, from: [f64; 2], to: [f64; 2]) {
        self.eis_command(&format!("move {:.3} {:.3}", from[0], from[1]));
        self.wait_cursor_near(from);
        self.eis_command("button 1");
        self.wait_window_active(title_fragment);
        let steps = 5usize;
        for step in 1..=steps {
            let t = step as f64 / steps as f64;
            let nx = from[0] + (to[0] - from[0]) * t;
            let ny = from[1] + (to[1] - from[1]) * t;
            self.eis_command(&format!("move {nx:.3} {ny:.3}"));
            if step == 1 || step == steps {
                self.wait_cursor_near([nx, ny]);
            }
        }
        self.eis_command("button 0");
        self.wait_window_active(title_fragment);
    }

    #[allow(dead_code, reason = "only desktop UI integration tests close KWin windows by title")]
    pub(super) fn close_window(&self, title_fragment: &str) {
        let script = format!(
            "for (const w of workspace.windowList()) {{\n\
             if ((w.caption && w.caption.includes({title:?})) \
             || String(w.resourceClass).includes({title:?})) {{\n\
               w.closeWindow();\n\
             }}\n\
             }}\n",
            title = title_fragment
        );
        self.run_kwin_script("acacia-close-test-window", &script);
    }

    #[allow(dead_code, reason = "only desktop UI integration tests drive EIS input")]
    fn eis_command(&mut self, command: &str) {
        self.eis
            .as_mut()
            .expect("Display::drag_pointer_abs requires Display::start_with_bus")
            .command(command);
    }

    #[allow(dead_code, reason = "only desktop UI integration tests poll KWin cursor state")]
    fn wait_cursor_near(&self, target: [f64; 2]) {
        wait_until(QUERY_TIMEOUT, POLL_INTERVAL, || {
            let marker = next_marker("ACACIA_CURSOR");
            let script = format!("console.warn({marker:?} + workspace.cursorPos.x + ',' + workspace.cursorPos.y);\n");
            let Some(line) = self.query_kwin_line(&marker, &script) else {
                return false;
            };
            let parts: Vec<f64> = line
                .split(',')
                .filter_map(|part| part.trim().parse::<f64>().ok())
                .collect();
            parts.len() == 2 && (parts[0] - target[0]).abs() <= 2.0 && (parts[1] - target[1]).abs() <= 2.0
        });
    }

    #[allow(
        dead_code,
        reason = "only desktop UI integration tests sync with KWin active windows"
    )]
    fn wait_window_active(&self, title_fragment: &str) {
        wait_until(QUERY_TIMEOUT, POLL_INTERVAL, || {
            let marker = next_marker("ACACIA_ACTIVE");
            let script = format!(
                "for (const w of workspace.windowList()) {{\n\
                 const cap = w.caption ? String(w.caption) : '';\n\
                 const cls = w.resourceClass ? String(w.resourceClass) : '';\n\
                 if ((cap.includes({title:?}) || cls.includes({title:?})) && w.active) {{\n\
                   console.warn({marker:?} + '1');\n\
                 }}\n\
                 }}\n",
                title = title_fragment,
                marker = marker
            );
            self.query_kwin_line(&marker, &script).is_some()
        });
    }

    #[allow(dead_code, reason = "only desktop UI integration tests query KWin script logs")]
    fn query_kwin_line(&self, marker: &str, script: &str) -> Option<String> {
        self.run_kwin_script(marker, script);
        let logs = self.compositor.logs();
        let pos = logs.rfind(marker)?;
        Some(logs[pos + marker.len()..].lines().next().unwrap_or("").to_owned())
    }

    fn run_kwin_script(&self, plugin_name: &str, script: &str) {
        let dbus_address = self
            .dbus_address
            .as_deref()
            .expect("KWin scripting requires Display::start_with_bus");
        let qdbus_bin = self.qdbus_bin.as_ref().expect("KWin scripting requires qdbus");
        let script_path = self.runtime.path().join(format!("{plugin_name}.js"));
        fs::write(&script_path, script)
            .unwrap_or_else(|error| panic!("write KWin script {}: {error}", script_path.display()));

        let _ = Command::new(qdbus_bin)
            .env("DBUS_SESSION_BUS_ADDRESS", dbus_address)
            .args([
                "org.kde.KWin",
                "/Scripting",
                "org.kde.kwin.Scripting.unloadScript",
                plugin_name,
            ])
            .output();

        let load = Command::new(qdbus_bin)
            .env("DBUS_SESSION_BUS_ADDRESS", dbus_address)
            .args([
                "org.kde.KWin",
                "/Scripting",
                "org.kde.kwin.Scripting.loadScript",
                script_path.to_str().expect("UTF-8 KWin script path"),
                plugin_name,
            ])
            .output()
            .expect("invoke qdbus loadScript");
        assert!(
            load.status.success(),
            "qdbus loadScript failed: {}\nstderr: {}",
            load.status,
            String::from_utf8_lossy(&load.stderr)
        );

        let start = Command::new(qdbus_bin)
            .env("DBUS_SESSION_BUS_ADDRESS", dbus_address)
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

#[allow(dead_code, reason = "only desktop UI integration tests query KWin script logs")]
fn next_marker(prefix: &str) -> String {
    static QUERY_NONCE: AtomicUsize = AtomicUsize::new(0);
    let nonce = QUERY_NONCE.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}:{nonce}:")
}

#[allow(dead_code, reason = "only desktop UI integration tests drive KWin scripting")]
fn find_qdbus() -> PathBuf {
    which::which("qdbus")
        .or_else(|_| which::which("qdbus-qt6"))
        .expect("qdbus or qdbus-qt6 must be installed to control virtual KWin windows")
}

#[allow(dead_code, reason = "only desktop UI integration tests drive EIS input")]
struct EisPointer {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
}

#[allow(dead_code, reason = "only desktop UI integration tests drive EIS input")]
impl EisPointer {
    fn start(dbus_address: &str, init_x: f64, init_y: f64) -> Self {
        let mut child = Command::new("python3")
            .arg("-u")
            .arg("-c")
            .arg(EIS_DAEMON_PYTHON)
            .arg(format!("{init_x:.3}"))
            .arg(format!("{init_y:.3}"))
            .env("DBUS_SESSION_BUS_ADDRESS", dbus_address)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn KWin EIS daemon helper");
        let stdin = child.stdin.take().expect("EIS helper stdin");
        let mut stdout = BufReader::new(child.stdout.take().expect("EIS helper stdout"));
        let mut line = String::new();
        let bytes = stdout.read_line(&mut line).expect("read EIS ready banner");
        assert!(bytes > 0 && line.trim() == "ready", "unexpected EIS banner: {line:?}");
        Self {
            child,
            stdin: Some(stdin),
            stdout,
        }
    }

    fn command(&mut self, command: &str) {
        let stdin = self.stdin.as_mut().expect("EIS helper stdin open");
        writeln!(stdin, "{command}").expect("write EIS command");
        stdin.flush().expect("flush EIS command");
        let mut line = String::new();
        let bytes = self.stdout.read_line(&mut line).expect("read EIS reply");
        assert!(
            bytes > 0 && line.trim() == "ok",
            "EIS command {command:?} failed: {line:?}"
        );
    }
}

impl Drop for EisPointer {
    fn drop(&mut self) {
        if let Some(mut stdin) = self.stdin.take() {
            let _ = writeln!(stdin, "quit");
            let _ = stdin.flush();
        }
        if self.child.wait_timeout(Duration::from_secs(5)).ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[allow(dead_code, reason = "only desktop UI integration tests inject EIS pointer events")]
const EIS_DAEMON_PYTHON: &str = r#"
import ctypes, select, sys

x0, y0 = float(sys.argv[1]), float(sys.argv[2])
glib = ctypes.CDLL("libglib-2.0.so.0")
gobj = ctypes.CDLL("libgobject-2.0.so.0")
gio = ctypes.CDLL("libgio-2.0.so.0")
libei = ctypes.CDLL("libei.so.1")

glib.g_variant_new_int32.argtypes = [ctypes.c_int32]
glib.g_variant_new_int32.restype = ctypes.c_void_p
glib.g_variant_new_tuple.argtypes = [ctypes.POINTER(ctypes.c_void_p), ctypes.c_size_t]
glib.g_variant_new_tuple.restype = ctypes.c_void_p
glib.g_variant_type_new.argtypes = [ctypes.c_char_p]
glib.g_variant_type_new.restype = ctypes.c_void_p
glib.g_variant_get_child.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_char_p]
glib.g_variant_unref.argtypes = [ctypes.c_void_p]
gobj.g_object_unref.argtypes = [ctypes.c_void_p]
gio.g_bus_get_sync.argtypes = [ctypes.c_int, ctypes.c_void_p, ctypes.POINTER(ctypes.c_void_p)]
gio.g_bus_get_sync.restype = ctypes.c_void_p
gio.g_dbus_connection_call_with_unix_fd_list_sync.argtypes = [
    ctypes.c_void_p, ctypes.c_char_p, ctypes.c_char_p, ctypes.c_char_p,
    ctypes.c_char_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_int,
    ctypes.c_int, ctypes.c_void_p, ctypes.POINTER(ctypes.c_void_p),
    ctypes.c_void_p, ctypes.POINTER(ctypes.c_void_p),
]
gio.g_dbus_connection_call_with_unix_fd_list_sync.restype = ctypes.c_void_p
gio.g_dbus_connection_call_sync.argtypes = [
    ctypes.c_void_p, ctypes.c_char_p, ctypes.c_char_p, ctypes.c_char_p,
    ctypes.c_char_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_int,
    ctypes.c_int, ctypes.c_void_p, ctypes.POINTER(ctypes.c_void_p),
]
gio.g_dbus_connection_call_sync.restype = ctypes.c_void_p
gio.g_unix_fd_list_get.argtypes = [
    ctypes.c_void_p, ctypes.c_int, ctypes.POINTER(ctypes.c_void_p),
]
gio.g_unix_fd_list_get.restype = ctypes.c_int

err = ctypes.c_void_p()
conn = gio.g_bus_get_sync(2, None, ctypes.byref(err))
assert conn and not err.value, "dbus connect failed"

cap = glib.g_variant_new_int32(6)
children = (ctypes.c_void_p * 1)(cap)
params = glib.g_variant_new_tuple(children, 1)
reply_type = glib.g_variant_type_new(b"(hi)")
out_fd_list = ctypes.c_void_p()
res = gio.g_dbus_connection_call_with_unix_fd_list_sync(
    conn, b"org.kde.KWin", b"/org/kde/KWin/EIS/RemoteDesktop",
    b"org.kde.KWin.EIS.RemoteDesktop", b"connectToEIS", params, reply_type,
    0, -1, None, ctypes.byref(out_fd_list), None, ctypes.byref(err),
)
assert res and not err.value, "connectToEIS failed"
fd_idx = ctypes.c_int32()
cookie = ctypes.c_int32()
glib.g_variant_get_child(res, 0, b"h", ctypes.byref(fd_idx))
glib.g_variant_get_child(res, 1, b"i", ctypes.byref(cookie))
ei_fd = gio.g_unix_fd_list_get(out_fd_list, fd_idx.value, ctypes.byref(err))
assert ei_fd >= 0 and not err.value, "g_unix_fd_list_get failed"
glib.g_variant_unref(res)
gobj.g_object_unref(out_fd_list)

libei.ei_new_sender.restype = ctypes.c_void_p
libei.ei_configure_name.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
libei.ei_setup_backend_fd.argtypes = [ctypes.c_void_p, ctypes.c_int]
libei.ei_setup_backend_fd.restype = ctypes.c_int
libei.ei_get_fd.argtypes = [ctypes.c_void_p]
libei.ei_get_fd.restype = ctypes.c_int
libei.ei_dispatch.argtypes = [ctypes.c_void_p]
libei.ei_get_event.argtypes = [ctypes.c_void_p]
libei.ei_get_event.restype = ctypes.c_void_p
libei.ei_event_get_type.argtypes = [ctypes.c_void_p]
libei.ei_event_get_type.restype = ctypes.c_int
libei.ei_event_unref.argtypes = [ctypes.c_void_p]
libei.ei_event_get_seat.argtypes = [ctypes.c_void_p]
libei.ei_event_get_seat.restype = ctypes.c_void_p
libei.ei_event_get_device.argtypes = [ctypes.c_void_p]
libei.ei_event_get_device.restype = ctypes.c_void_p
libei.ei_seat_bind_capabilities.argtypes = [
    ctypes.c_void_p, ctypes.c_int, ctypes.c_int, ctypes.c_int,
]
libei.ei_device_has_capability.argtypes = [ctypes.c_void_p, ctypes.c_int]
libei.ei_device_has_capability.restype = ctypes.c_bool
libei.ei_device_pointer_motion_absolute.argtypes = [
    ctypes.c_void_p, ctypes.c_double, ctypes.c_double,
]
libei.ei_device_button_button.argtypes = [
    ctypes.c_void_p, ctypes.c_uint32, ctypes.c_bool,
]
libei.ei_device_frame.argtypes = [ctypes.c_void_p, ctypes.c_uint64]
libei.ei_device_start_emulating.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
libei.ei_device_stop_emulating.argtypes = [ctypes.c_void_p]
libei.ei_now.argtypes = [ctypes.c_void_p]
libei.ei_now.restype = ctypes.c_uint64
libei.ei_unref.argtypes = [ctypes.c_void_p]

ei = libei.ei_new_sender(None)
libei.ei_configure_name(ei, b"acacia-editor-hierarchy-test")
assert libei.ei_setup_backend_fd(ei, ei_fd) == 0
poll_fd = libei.ei_get_fd(ei)

abs_dev = None
while abs_dev is None:
    libei.ei_dispatch(ei)
    while True:
        ev = libei.ei_get_event(ei)
        if not ev:
            break
        etype = libei.ei_event_get_type(ev)
        if etype == 3:
            seat = libei.ei_event_get_seat(ev)
            libei.ei_seat_bind_capabilities(seat, 2, 16, 0)
        elif etype == 8:
            dev = libei.ei_event_get_device(ev)
            if libei.ei_device_has_capability(dev, 2) and libei.ei_device_has_capability(dev, 16):
                abs_dev = dev
        libei.ei_event_unref(ev)
    if abs_dev is None:
        ready, _, _ = select.select([poll_fd], [], [], 5.0)
        assert ready, "timed out waiting for EIS absolute pointer+button device"

BTN_LEFT = 0x110
libei.ei_device_start_emulating(abs_dev, 1)
libei.ei_device_pointer_motion_absolute(abs_dev, x0, y0)
libei.ei_device_frame(abs_dev, libei.ei_now(ei))
libei.ei_dispatch(ei)
print("ready", flush=True)

for raw in sys.stdin:
    parts = raw.strip().split()
    if not parts:
        continue
    cmd = parts[0]
    if cmd == "move":
        libei.ei_device_pointer_motion_absolute(abs_dev, float(parts[1]), float(parts[2]))
        libei.ei_device_frame(abs_dev, libei.ei_now(ei))
        libei.ei_dispatch(ei)
        print("ok", flush=True)
    elif cmd == "button":
        libei.ei_device_button_button(abs_dev, BTN_LEFT, parts[1] == "1")
        libei.ei_device_frame(abs_dev, libei.ei_now(ei))
        libei.ei_dispatch(ei)
        print("ok", flush=True)
    elif cmd == "quit":
        break

libei.ei_device_stop_emulating(abs_dev)
libei.ei_dispatch(ei)
libei.ei_unref(ei)
disc_args = (ctypes.c_void_p * 1)(glib.g_variant_new_int32(cookie.value))
disc_params = glib.g_variant_new_tuple(disc_args, 1)
gio.g_dbus_connection_call_sync(
    conn, b"org.kde.KWin", b"/org/kde/KWin/EIS/RemoteDesktop",
    b"org.kde.KWin.EIS.RemoteDesktop", b"disconnect", disc_params,
    None, 0, -1, None, None,
)
gobj.g_object_unref(conn)
"#;

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn normal_close_subprocess_releases_ui_thread_locals_without_aborting() {
    if std::env::var_os("ACACIA_EDITOR_SHELL_NORMAL_CLOSE_TEST").as_deref()
        != Some(std::ffi::OsStr::new("1"))
    {
        eprintln!("skipping normal-close probe without explicit opt-in");
        return;
    }
    if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
        eprintln!("skipping opted-in normal-close probe without a graphical session");
        return;
    }

    let temp = tempfile::tempdir().unwrap();
    let project =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/sample-3d-minimal");
    let socket = temp.path().join("editor.sock");
    let mut child = Command::new(env!("CARGO_BIN_EXE_acacia-editor-shell"))
        .arg(project)
        .env("ACACIA_EDITOR_SHELL_CLOSE_PROBE", "1")
        .env("ACACIA_EDITOR_SHELL_SERVE", &socket)
        .env("XDG_CONFIG_HOME", temp.path().join("config"))
        .env("XDG_STATE_HOME", temp.path().join("state"))
        .env("XDG_CACHE_HOME", temp.path().join("cache"))
        .env("XDG_DATA_HOME", temp.path().join("data"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let stdout_reader = std::thread::spawn(move || {
        let mut output = String::new();
        stdout.read_to_string(&mut output).unwrap();
        output
    });
    let mut stderr = child.stderr.take().unwrap();
    let stderr_reader = std::thread::spawn(move || {
        let mut output = String::new();
        stderr.read_to_string(&mut output).unwrap();
        output
    });

    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("normal-close probe did not exit within 30 seconds");
        }
        std::thread::sleep(Duration::from_millis(25));
    };

    let _stdout = stdout_reader.join().unwrap();
    let output = stderr_reader.join().unwrap();
    assert!(status.success(), "editor exited with {status}:\n{output}");
    for signature in [
        "cannot access a Thread Local Storage value during or after destruction",
        "fatal runtime error",
        "thread panicked while processing panic",
    ] {
        assert!(
            !output.contains(signature),
            "normal close retained abort signature `{signature}`:\n{output}"
        );
    }
    assert!(
        !socket.exists(),
        "normal close left its control socket behind"
    );
}

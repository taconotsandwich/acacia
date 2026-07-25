use super::*;
use acacia_engine_packages::feature_sync::resolve_editor_build_plan;

include!("tests/cli.rs");
include!("tests/runner.rs");
include!("tests/cache.rs");
include!("tests/prewarm.rs");
include!("tests/tiers.rs");
include!("tests/coverage.rs");
include!("tests/platform.rs");
#[path = "tests/mac_input.rs"]
mod mac_input;

use mac_input::*;

#[derive(Debug)]
struct MacProcessInfo {
    pid: u64,
}

#[derive(Debug)]
struct MacWindowInfo {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl MacWindowInfo {
    fn game_view_stage_point(&self) -> (f64, f64) {
        (
            self.x + self.width * 0.49,
            self.y + (self.height * 0.32).clamp(180.0, self.height - 160.0),
        )
    }
}

struct MacAppGuard {
    child: Option<std::process::Child>,
    log_path: PathBuf,
    home_path: PathBuf,
}

impl MacAppGuard {
    fn wait_for_exit(&mut self, timeout: Duration) -> bool {
        let Some(child) = self.child.as_mut() else {
            return true;
        };
        match child.wait_timeout(timeout) {
            Ok(Some(_)) => {
                self.child = None;
                true
            }
            Ok(None) | Err(_) => false,
        }
    }
}

impl Drop for MacAppGuard {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            if !matches!(child.try_wait(), Ok(Some(_))) {
                request_macos_editor_quit();
                let _ = child.wait_timeout(Duration::from_secs(2));
            }
            if !matches!(child.try_wait(), Ok(Some(_))) {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        let _ = std::fs::remove_dir_all(&self.home_path);
    }
}

#[derive(Default)]
struct MacInputGuard {
    mouse_down: Option<(f64, f64)>,
    key_down: Option<u16>,
}

impl MacInputGuard {
    fn release_all(&mut self) {
        if let Some(key_code) = self.key_down.take() {
            macos_key_up(key_code);
        }
        if let Some((x, y)) = self.mouse_down.take() {
            macos_mouse_up(x, y);
        }
    }
}

impl Drop for MacInputGuard {
    fn drop(&mut self) {
        self.release_all();
    }
}

const MAC_KEY_W: u16 = 13;
const MAC_KEY_Q: u16 = 12;
const MAC_KEY_ESCAPE: u16 = 53;
const MAC_MOD_COMMAND: u32 = 1 << 20;

fn build_macos_editor_app(root: &Path) {
    let status = Command::new("just")
        .current_dir(root)
        .arg("bundle")
        .arg("build")
        .arg("full")
        .arg("--")
        .arg("--target-platform")
        .arg("macos")
        .status()
        .expect("start macOS editor app bundler");
    assert!(
        status.success(),
        "just bundle build full -- --target-platform macos failed with {status}"
    );
}

fn launch_macos_editor_app(
    root: &Path,
    app_dir: &Path,
    project: &Path,
    socket: &Path,
    artifact_dir: &Path,
) -> MacAppGuard {
    let log_path = artifact_dir.join("acacia-editor-shell.log");
    let log = std::fs::File::create(&log_path).expect("create editor shell log");
    let stderr = log.try_clone().expect("clone editor shell log");
    let home = std::env::temp_dir().join(format!("acacia-ui-home-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("create isolated mac UI smoke HOME");
    // The launcher is the bundle's front door and the only thing that spawns the
    // editor shell (with ACACIA_EDITOR_PROJECT); this harness targets the editor's
    // native window, so it mirrors that spawn against the staged bundle's sibling
    // acacia-editor-shell symlink -- which also keeps current_exe-relative lookups
    // (bundled dotnet, editor package) resolving inside the .app.
    let editor_shell = app_dir.join("Contents/MacOS/acacia-editor-shell");
    let mut command = Command::new(&editor_shell);
    command
        .current_dir(root)
        .env("HOME", &home)
        .env("ACACIA_EDITOR_PROJECT", project)
        .env("ACACIA_EDITOR_SHELL_SERVE", socket)
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(stderr));
    if std::env::var_os("ACACIA_EDITOR_DOTNET_DIR").is_none() {
        let dotnet_dir = app_dir.join("Contents/lib/dotnet");
        if dotnet_dir.join("Acacia.Editor.dll").is_file()
            && dotnet_dir
                .join("Acacia.Editor.runtimeconfig.json")
                .is_file()
        {
            command.env("ACACIA_EDITOR_DOTNET_DIR", dotnet_dir);
        }
    }
    let child = command.spawn().expect("launch bundled macOS editor shell");
    MacAppGuard {
        child: Some(child),
        log_path,
        home_path: home,
    }
}

fn copy_dir_recursive(source: &Path, destination: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(destination)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let source_path = entry.path();
        let destination_path = destination.join(entry.file_name());
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            copy_dir_recursive(&source_path, &destination_path)?;
        } else if file_type.is_file() {
            std::fs::copy(&source_path, &destination_path)?;
        }
    }
    Ok(())
}

fn wait_for_live_editor(socket: &Path, timeout: Duration) {
    let started = Instant::now();
    while started.elapsed() < timeout {
        if socket.exists() {
            if let Ok(value) = live_request(
                socket,
                &serde_json::json!({ "api": "Acacia.Editor.Headless.DescribeRoutes", "arguments": {} }),
            ) {
                if value["error"].is_null() {
                    return;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    panic!(
        "live editor socket did not become ready: {}",
        socket.display()
    );
}

fn live_value(socket: &Path, request: serde_json::Value) -> serde_json::Value {
    let response = live_request(socket, &request)
        .unwrap_or_else(|err| panic!("live request failed to send {request}: {err}"));
    assert!(
        response["error"].is_null(),
        "live request returned error for {request}: {response}"
    );
    response["value"].clone()
}

fn live_request(socket: &Path, request: &serde_json::Value) -> Result<serde_json::Value, String> {
    use std::io::{BufRead, Write};
    use std::os::unix::net::UnixStream;

    let mut stream = UnixStream::connect(socket).map_err(|err| format!("connect socket: {err}"))?;
    let line = serde_json::to_string(&request).map_err(|err| format!("encode request: {err}"))?;
    stream
        .write_all(line.as_bytes())
        .and_then(|_| stream.write_all(b"\n"))
        .and_then(|_| stream.flush())
        .map_err(|err| format!("write request: {err}"))?;
    let mut reader = std::io::BufReader::new(stream);
    let mut response = String::new();
    reader
        .read_line(&mut response)
        .map_err(|err| format!("read response: {err}"))?;
    serde_json::from_str(response.trim()).map_err(|err| format!("parse response: {err}"))
}

fn wait_for_editor_job(socket: &Path, job_id: u64, timeout: Duration) {
    let started = Instant::now();
    while started.elapsed() < timeout {
        let jobs = live_value(
            socket,
            serde_json::json!({ "api": "Acacia.Editor.Session.Jobs.List", "arguments": {} }),
        );
        let Some(job) = jobs
            .as_array()
            .and_then(|jobs| jobs.iter().find(|job| job["id"].as_u64() == Some(job_id)))
        else {
            std::thread::sleep(Duration::from_millis(250));
            continue;
        };
        match job["status"].as_str() {
            Some("Succeeded") => return,
            Some("Failed") | Some("Cancelled") => {
                panic!("editor job {job_id} did not succeed: {job}")
            }
            _ => std::thread::sleep(Duration::from_millis(250)),
        }
    }
    panic!("timed out waiting for editor job {job_id}");
}

fn wait_for_macos_editor_window(timeout: Duration) -> (MacProcessInfo, MacWindowInfo) {
    let started = Instant::now();
    while started.elapsed() < timeout {
        for process in macos_acacia_processes() {
            if let Ok(info) = macos_window_info(&process) {
                return (process, info);
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    panic!(
        "macOS editor process did not expose a native window; candidates:\n{}",
        macos_acacia_process_diagnostics()
    );
}

fn macos_acacia_processes() -> Vec<MacProcessInfo> {
    let script = r#"
tell application "System Events"
set outputRows to {}
repeat with proc in processes
    set procName to name of proc as text
    if procName contains "acacia" or procName contains "Acacia" then set end of outputRows to procName & "," & (unix id of proc as text)
end repeat
set AppleScript's text item delimiters to linefeed
return outputRows as text
end tell
"#;
    osascript(script)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let (_, pid) = line.trim().rsplit_once(',')?;
            Some(MacProcessInfo {
                pid: pid.trim().parse().ok()?,
            })
        })
        .collect()
}

fn macos_acacia_process_diagnostics() -> String {
    let script = r#"
tell application "System Events"
set outputRows to {}
repeat with proc in processes
    set procName to name of proc as text
    if procName contains "acacia" or procName contains "Acacia" then
        set windowCount to 0
        try
            set windowCount to count of windows of proc
        end try
        set end of outputRows to procName & "," & (unix id of proc as text) & ",windows=" & (windowCount as text)
    end if
end repeat
set AppleScript's text item delimiters to linefeed
return outputRows as text
end tell
"#;
    osascript(script).unwrap_or_else(|err| format!("diagnostics failed: {err}"))
}

fn macos_window_info(process: &MacProcessInfo) -> Result<MacWindowInfo, String> {
    let process = applescript_process_selector(process);
    let script = format!(
        r#"
tell application "System Events"
tell {process}
    if (count of windows) = 0 then error "no windows"
    tell window 1
        set p to position
        set s to size
        set t to name
        return (item 1 of p as text) & "," & (item 2 of p as text) & "," & (item 1 of s as text) & "," & (item 2 of s as text) & "," & t
    end tell
end tell
end tell
"#
    );
    let output = osascript(&script)?;
    let parts = output.trim().splitn(5, ',').collect::<Vec<_>>();
    if parts.len() != 5 {
        return Err(format!("unexpected window info: {output}"));
    }
    Ok(MacWindowInfo {
        x: parts[0]
            .parse::<f64>()
            .map_err(|err| format!("parse window x: {err}"))?,
        y: parts[1]
            .parse::<f64>()
            .map_err(|err| format!("parse window y: {err}"))?,
        width: parts[2]
            .parse::<f64>()
            .map_err(|err| format!("parse window width: {err}"))?,
        height: parts[3]
            .parse::<f64>()
            .map_err(|err| format!("parse window height: {err}"))?,
    })
}

fn activate_macos_process(process: &MacProcessInfo) {
    let process = applescript_process_selector(process);
    let script = format!(
        r#"
tell application "System Events"
tell {process}
    set frontmost to true
    if (count of windows) > 0 then perform action "AXRaise" of window 1
end tell
end tell
"#
    );
    osascript(&script).expect("activate macOS editor process");
    std::thread::sleep(Duration::from_millis(250));
}

fn request_macos_editor_quit() {
    let Some(process_info) = macos_acacia_processes().into_iter().next() else {
        return;
    };
    let process = applescript_process_selector(&process_info);
    let script = format!(
        r#"
tell application "System Events"
tell {process}
    set frontmost to true
end tell
keystroke "q" using command down
end tell
"#
    );
    let _ = osascript(&script);
}

fn macos_menu_bar_items(process: &MacProcessInfo) -> Vec<String> {
    let process = applescript_process_selector(process);
    let script = format!(
        r#"
tell application "System Events"
tell {process}
    set outputRows to name of every menu bar item of menu bar 1
    set AppleScript's text item delimiters to linefeed
    return outputRows as text
end tell
end tell
"#
    );
    osascript(&script)
        .expect("read macOS menu bar items")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

fn capture_macos_screenshot(path: &Path) {
    let status = Command::new("screencapture")
        .arg("-x")
        .arg(path)
        .status()
        .expect("run screencapture");
    assert!(status.success(), "screencapture failed with {status}");
}

fn macos_accessibility_tree(process: &MacProcessInfo) -> String {
    let process = applescript_process_selector(process);
    let script = format!(
        r#"
tell application "System Events"
tell {process}
    if (count of windows) = 0 then error "no windows"
    set outputRows to {{}}
    set elements to entire contents of window 1
    repeat with elementRef in elements
        set roleText to ""
        set nameText to ""
        try
            set roleText to role of elementRef as text
        end try
        try
            set nameText to name of elementRef as text
        end try
        set end of outputRows to roleText & " " & nameText
        if (count of outputRows) > 500 then exit repeat
    end repeat
    set AppleScript's text item delimiters to linefeed
    return outputRows as text
end tell
end tell
"#
    );
    osascript(&script).expect("dump macOS accessibility tree")
}

fn open_and_cancel_macos_file_dialog(process: &MacProcessInfo) {
    activate_macos_process(process);
    let before = macos_dialog_counts(process);
    let process_selector = applescript_process_selector(process);
    let script = format!(
        r#"
tell application "System Events"
tell {process_selector}
    click menu bar item "File" of menu bar 1
    tell menu "File" of menu bar item "File" of menu bar 1
        repeat with itemRef in menu items
            if (name of itemRef as text) begins with "Open World" then
                click itemRef
                return "clicked"
            end if
        end repeat
    end tell
end tell
end tell
error "Open World menu item not found"
"#
    );
    osascript(&script).expect("open native macOS file dialog from menu");
    wait_for_macos_dialog_change(process, before, Duration::from_secs(10));
    macos_key_chord(&[], MAC_KEY_ESCAPE);
    wait_for_macos_dialog_settled(process, before, Duration::from_secs(10));
}

fn macos_dialog_counts(process: &MacProcessInfo) -> (u64, u64) {
    let process = applescript_process_selector(process);
    let script = format!(
        r#"
tell application "System Events"
tell {process}
    set windowCount to count of windows
    set sheetCount to 0
    repeat with win in windows
        set sheetCount to sheetCount + (count of sheets of win)
    end repeat
    return (windowCount as text) & "," & (sheetCount as text)
end tell
end tell
"#
    );
    let output = osascript(&script).expect("read macOS dialog counts");
    parse_count_pair(output.trim()).expect("parse macOS dialog counts")
}

fn wait_for_macos_dialog_change(process: &MacProcessInfo, before: (u64, u64), timeout: Duration) {
    let started = Instant::now();
    while started.elapsed() < timeout {
        let now = macos_dialog_counts(process);
        if now.0 > before.0 || now.1 > before.1 {
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    panic!("native file dialog did not appear for process {process:?}");
}

fn wait_for_macos_dialog_settled(process: &MacProcessInfo, before: (u64, u64), timeout: Duration) {
    let started = Instant::now();
    while started.elapsed() < timeout {
        let now = macos_dialog_counts(process);
        if now.0 <= before.0 && now.1 <= before.1 {
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    panic!("native file dialog did not dismiss for process {process:?}");
}

fn parse_count_pair(value: &str) -> Option<(u64, u64)> {
    let (first, second) = value.split_once(',')?;
    Some((first.trim().parse().ok()?, second.trim().parse().ok()?))
}

fn assert_json_array_contains(value: &serde_json::Value, expected: &str, message: &str) {
    let contains = value
        .as_array()
        .map(|items| items.iter().any(|item| item.as_str() == Some(expected)))
        .unwrap_or(false);
    assert!(contains, "{message}: {value}");
}

fn json_number_pair(value: &serde_json::Value) -> Option<(f64, f64)> {
    let values = value.as_array()?;
    Some((values.first()?.as_f64()?, values.get(1)?.as_f64()?))
}

fn applescript_process_selector(process: &MacProcessInfo) -> String {
    format!("(first process whose unix id is {})", process.pid)
}

fn osascript(script: &str) -> Result<String, String> {
    let mut command = Command::new("osascript");
    for line in script.lines().filter(|line| !line.trim().is_empty()) {
        command.arg("-e").arg(line);
    }
    let output = command
        .output()
        .map_err(|err| format!("start osascript: {err}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        Err(format!(
            "osascript failed with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

fn program_exists(program: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    program_exists_in_path(program, &path)
}

fn missing_programs_in_path<'a>(programs: &'a [&'a str], path: &OsStr) -> Vec<&'a str> {
    programs
        .iter()
        .copied()
        .filter(|program| !program_exists_in_path(program, path))
        .collect()
}

fn program_exists_in_path(program: &str, path: &OsStr) -> bool {
    std::env::split_paths(path).any(|dir| dir.join(program).is_file())
}

#[derive(Debug)]
struct MacProcessInfo {
    pid: u64,
}

#[derive(Debug)]
struct MacWindowInfo {
    width: f64,
    height: f64,
}

struct MacAppGuard {
    child: Option<std::process::Child>,
    log_path: PathBuf,
    home_path: PathBuf,
}

impl MacAppGuard {
    fn process_info(&self) -> MacProcessInfo {
        MacProcessInfo {
            pid: self
                .child
                .as_ref()
                .expect("editor shell child process")
                .id() as u64,
        }
    }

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
                request_macos_editor_quit(&MacProcessInfo {
                    pid: child.id() as u64,
                });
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

// Shared System Events handlers for the native panels this harness drives. The
// panel's buttons sit a couple of levels below the window (an NSOpenPanel keeps
// them under its split group), and `entire contents` of a file panel enumerates
// the whole file browser -- minutes, not seconds -- so the search is a bounded
// breadth-first walk instead. Handlers take the pid so the text stays constant
// across the scripts that reuse it.
const MAC_DIALOG_SCRIPT_HELPERS: &str = r#"
on dialogTargets(pidValue)
    set targets to {}
    tell application "System Events"
        tell (first process whose unix id is pidValue)
            repeat with windowRef in windows
                repeat with sheetRef in sheets of windowRef
                    set end of targets to sheetRef
                end repeat
                set subroleText to ""
                try
                    set subroleText to subrole of windowRef as text
                end try
                if subroleText is not "AXStandardWindow" then set end of targets to windowRef
            end repeat
        end tell
    end tell
    return targets
end dialogTargets
on collectButtons(container, maxDepth)
    set found to {}
    set frontier to {container}
    set level to 0
    repeat while level < maxDepth
        set nextLevel to {}
        repeat with parentRef in frontier
            set kids to {}
            try
                tell application "System Events" to set kids to UI elements of parentRef
            end try
            repeat with kidRef in kids
                set roleText to ""
                try
                    tell application "System Events" to set roleText to role of kidRef as text
                end try
                if roleText is "AXButton" then set end of found to kidRef
                set end of nextLevel to kidRef
            end repeat
        end repeat
        set frontier to nextLevel
        set level to level + 1
    end repeat
    return found
end collectButtons
on buttonName(buttonRef)
    set nameText to ""
    try
        tell application "System Events" to set nameText to name of buttonRef as text
    end try
    return nameText
end buttonName
"#;

fn build_macos_editor_app(root: &Path) {
    let status = Command::new("just")
        .current_dir(root)
        .env_remove("CARGO_BUILD_TARGET")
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
    let log_path = artifact_dir.join("acacia-editor-app.log");
    let log = std::fs::File::create(&log_path).expect("create editor shell log");
    let stderr = log.try_clone().expect("clone editor shell log");
    let home = std::env::temp_dir().join(format!("acacia-ui-home-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("create isolated mac UI smoke HOME");
    // The isolated HOME starts with no caches, so a cold editor boot would
    // download the pinned .NET SDK inside the step budget. That cache is
    // machine-level and content-addressed, so share the host's copy instead;
    // without one the editor still falls back to downloading.
    if let Some(real_home) = std::env::var_os("HOME") {
        let host_sdk_cache =
            PathBuf::from(real_home).join("Library/Caches/acacia/toolchains/dotnet");
        if host_sdk_cache.is_dir() {
            let staged = home.join("Library/Caches/acacia/toolchains");
            std::fs::create_dir_all(&staged).expect("stage isolated toolchain cache dir");
            std::os::unix::fs::symlink(&host_sdk_cache, staged.join("dotnet"))
                .expect("share host .NET SDK cache with isolated HOME");
        }
    }
    // The launcher is the bundle's front door and the only thing that spawns the
    // editor (with ACACIA_EDITOR_PROJECT); this harness targets the editor's
    // native window, so it mirrors that spawn against the editor the install
    // layout places in the staged bundle's helper app -- which also keeps
    // current_exe-relative lookups (bundled dotnet, editor package) resolving
    // inside the .app -- and passes `--serve=<socket>` so the editor opens the
    // control socket the smoke drives.
    let bundle = Bundle::macos(app_dir.join("Contents"));
    let editor_app = bundle.tool(Tool::Editor);
    let mut serve = std::ffi::OsString::from("--serve=");
    serve.push(socket);
    let mut command = Command::new(&editor_app);
    command
        .current_dir(root)
        .arg(serve)
        .env("HOME", &home)
        .env("ACACIA_EDITOR_PROJECT", project)
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(stderr));
    // Rustup, Cargo and NuGet keep their toolchains and caches under HOME by
    // default, so the isolated HOME would hide them from plugin and C# builds.
    // Point those at the host's copies instead.
    if let Some(real_home) = std::env::var_os("HOME").map(PathBuf::from) {
        for (variable, default) in [
            ("RUSTUP_HOME", ".rustup"),
            ("CARGO_HOME", ".cargo"),
            ("NUGET_PACKAGES", ".nuget/packages"),
        ] {
            if std::env::var_os(variable).is_none() && real_home.join(default).is_dir() {
                command.env(variable, real_home.join(default));
            }
        }
    }
    if std::env::var_os("ACACIA_EDITOR_DOTNET_DIR").is_none() {
        let dotnet_dir = bundle.dotnet_dir();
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
        if socket.exists()
            && let Ok(value) = live_request(socket, &serde_json::json!({ "api": "agentic.list", "arguments": {} }))
            && value["error"].is_null()
        {
            return;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    panic!(
        "live editor socket did not become ready: {}",
        socket.display()
    );
}

fn live_run(socket: &Path, operation: &str, arguments: serde_json::Value) -> Result<serde_json::Value, String> {
    let submitted = live_request(
        socket,
        &serde_json::json!({
            "api": "agentic.run",
            "arguments": { "operation": operation, "args": arguments }
        }),
    )?;
    if !submitted["error"].is_null() {
        return Err(format!("live run {operation} failed: {submitted}"));
    }
    let mut job = submitted["value"].clone();
    let job_id = job["jobId"].clone();
    let started = Instant::now();
    while matches!(job["status"].as_str(), Some("queued" | "running")) {
        if started.elapsed() >= Duration::from_secs(30) {
            return Err(format!("live run {operation} timed out: {job}"));
        }
        std::thread::sleep(Duration::from_millis(10));
        let observed = live_request(
            socket,
            &serde_json::json!({ "api": "agentic.observe", "arguments": { "jobId": job_id } }),
        )?;
        if !observed["error"].is_null() {
            return Err(format!("live observe {operation} failed: {observed}"));
        }
        job = observed["value"]["job"].clone();
    }
    Ok(job)
}

fn live_value(socket: &Path, operation: &str, arguments: serde_json::Value) -> serde_json::Value {
    let job = live_run(socket, operation, arguments)
        .unwrap_or_else(|err| panic!("live request failed for {operation}: {err}"));
    assert_eq!(
        job["status"], "succeeded",
        "live request returned error for {operation}: {job}"
    );
    job["result"]["value"].clone()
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

fn wait_for_macos_editor_window(process: &MacProcessInfo, timeout: Duration) -> MacWindowInfo {
    let started = Instant::now();
    while started.elapsed() < timeout {
        if let Ok(info) = macos_window_info(process) {
            return info;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    panic!(
        "macOS editor process {process:?} did not expose a native window; candidates:\n{}",
        macos_acacia_process_diagnostics()
    );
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
        set s to size
        return (item 1 of s as text) & "," & (item 2 of s as text)
    end tell
end tell
end tell
"#
    );
    let output = osascript(&script)?;
    let (width, height) = output
        .trim()
        .split_once(',')
        .ok_or_else(|| format!("unexpected window info: {output}"))?;
    Ok(MacWindowInfo {
        width: width
            .trim()
            .parse::<f64>()
            .map_err(|err| format!("parse window width: {err}"))?,
        height: height
            .trim()
            .parse::<f64>()
            .map_err(|err| format!("parse window height: {err}"))?,
    })
}

fn macos_frontmost_process_name() -> Option<String> {
    let script = r#"
tell application "System Events"
return name of (first application process whose frontmost is true)
end tell
"#;
    osascript(script)
        .ok()
        .filter(|name| !name.is_empty() && !name.contains('"') && !name.contains('\\'))
}

// The one moment the editor takes the front is its own launch: AppKit activates a
// freshly launched app, and nothing in this harness asks for focus afterwards.
// Hand the front back to whatever the user was in -- but only while the editor is
// still the one holding it, so a user who has since moved on keeps their choice.
fn restore_macos_front(process: &MacProcessInfo, previous: &str) {
    let pid = process.pid;
    let script = format!(
        r#"
tell application "System Events"
set frontProcess to first application process whose frontmost is true
if (unix id of frontProcess) is {pid} then set frontmost of (first application process whose name is "{previous}") to true
end tell
"#
    );
    let _ = osascript(&script);
}

// Menu bar item 1 is the Apple menu, so item 2 is always the application menu and
// its Quit item is the app's own graceful shutdown path -- the same one Command-Q
// reaches, minus the synthesized keystroke.
fn request_macos_editor_quit(process: &MacProcessInfo) {
    let process = applescript_process_selector(process);
    let script = format!(
        r#"
tell application "System Events"
tell {process}
    click menu bar item 2 of menu bar 1
    tell menu 1 of menu bar item 2 of menu bar 1
        repeat with itemRef in menu items
            if (name of itemRef as text) begins with "Quit" then
                click itemRef
                return "clicked"
            end if
        end repeat
    end tell
end tell
end tell
error "Quit menu item not found"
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

    let mut report = String::new();
    for _ in 0..3 {
        report = press_macos_dialog_cancel(process)
            .unwrap_or_else(|err| format!("cancel attempt failed: {err}"));
        if macos_dialog_settled(process, before, Duration::from_secs(4)) {
            return;
        }
    }
    panic!("native file dialog did not dismiss for process {process:?}\n{report}");
}

// Press the panel's own Cancel button, reporting the windows, sheets and buttons
// it walked on the way. The report is the panic text when a panel refuses to
// dismiss, which is the only time anyone reads it.
fn press_macos_dialog_cancel(process: &MacProcessInfo) -> Result<String, String> {
    let pid = process.pid;
    let script = format!(
        r#"{MAC_DIALOG_SCRIPT_HELPERS}
set outputRows to {{}}
set pressed to "none"
tell application "System Events"
    tell (first process whose unix id is {pid})
        repeat with idx from 1 to (count of windows)
            set windowRef to window idx
            set nameText to ""
            try
                set nameText to name of windowRef as text
            end try
            set subroleText to ""
            try
                set subroleText to subrole of windowRef as text
            end try
            set end of outputRows to "window " & (idx as text) & " name=" & nameText & " subrole=" & subroleText & " sheets=" & ((count of sheets of windowRef) as text)
        end repeat
    end tell
end tell
repeat with targetRef in my dialogTargets({pid})
    set buttonNames to {{}}
    repeat with buttonRef in my collectButtons(targetRef, 3)
        set nameText to my buttonName(buttonRef)
        set end of buttonNames to nameText
        if nameText is "Cancel" and pressed is "none" then
            tell application "System Events" to perform action "AXPress" of buttonRef
            set pressed to "Cancel"
        end if
    end repeat
    set AppleScript's text item delimiters to ", "
    set end of outputRows to "dialog buttons: " & (buttonNames as text)
end repeat
set AppleScript's text item delimiters to linefeed
return "pressed=" & pressed & linefeed & (outputRows as text)
"#
    );
    osascript(&script)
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

fn macos_dialog_settled(process: &MacProcessInfo, before: (u64, u64), timeout: Duration) -> bool {
    let started = Instant::now();
    while started.elapsed() < timeout {
        let now = macos_dialog_counts(process);
        if now.0 <= before.0 && now.1 <= before.1 {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}

fn parse_count_pair(value: &str) -> Option<(u64, u64)> {
    let (first, second) = value.split_once(',')?;
    Some((first.trim().parse().ok()?, second.trim().parse().ok()?))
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

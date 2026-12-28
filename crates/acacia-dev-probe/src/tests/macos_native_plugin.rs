// A real project on the staged bundle: an editor plugin crate that opening the
// project builds, editor C# that imports it, a command from each reached
// through its declared path in the native menu bar, a rebuild that swaps both,
// and Play. Driven like the smoke: System Events
// against the spawned pid, plus the control socket. Both sides append to one
// events file, so the order of loads and commands is on record.

const PROBE_PLUGIN_SOURCE: &str = r#"use std::ffi::{c_char, c_void, CStr};
use std::io::Write;

use acacia::plugin::{export_plugin, PluginHost, PLUGIN_OK};

/// `ACACIA_EDITOR_SERVICE` from `acacia_plugin.h`. The editor service is a C
/// table a plugin binds from the header, as a C or C++ plugin does; the Rust
/// facade has no editor API, as the editor's typed API is C#.
const EDITOR_SERVICE: &CStr = c"acacia.editor";
const EDITOR_SERVICE_VERSION: u32 = 0;

/// `acacia_editor_event_fn` from `acacia_plugin.h`.
pub type EditorEventFn = unsafe extern "C" fn(event_json: *const c_char, user: *mut c_void);

/// `acacia_editor_command_fn` from `acacia_plugin.h`.
pub type EditorCommandFn = unsafe extern "C" fn(user: *mut c_void);

/// `acacia_editor_service` from `acacia_plugin.h`.
#[repr(C)]
pub struct EditorService {
    pub subscribe: unsafe extern "C" fn(kind: *const c_char, callback: Option<EditorEventFn>, user: *mut c_void) -> i32,
    pub add_command: unsafe extern "C" fn(
        id: *const c_char,
        menu_path: *const c_char,
        run: Option<EditorCommandFn>,
        user: *mut c_void,
    ) -> i32,
    pub call:
        unsafe extern "C" fn(api: *const c_char, arguments_json: *const c_char, out_json: *mut *const c_char) -> i32,
}

const GENERATION: i32 = GENERATION_VALUE;
const EVENTS: &str = EVENTS_PATH;

fn note(event: &str) {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(EVENTS)
        .unwrap();
    writeln!(file, "{event} {GENERATION}").unwrap();
}

unsafe extern "C" fn on_command(_user: *mut c_void) {
    note("native-command");
}

#[unsafe(no_mangle)]
pub extern "C" fn probe_generation() -> i32 {
    GENERATION
}

fn on_load(host: &PluginHost) -> Result<(), String> {
    // SAFETY: `get_service` is the host's own function, and the name is
    // NUL-terminated.
    let table = unsafe { (host.get_service)(EDITOR_SERVICE.as_ptr(), EDITOR_SERVICE_VERSION) }.cast::<EditorService>();
    // SAFETY: the editor offers a `'static` `EditorService` as `acacia.editor`, and the host
    // returns null for anything it does not offer.
    let Some(editor) = (unsafe { table.as_ref() }) else {
        // Play loads the plugin as a game does, where no editor service exists.
        note("runtime-load");
        return Ok(());
    };
    // SAFETY: `add_command` is the editor's own function, the id and menu path
    // are NUL-terminated literals, and the callback matches `EditorCommandFn`.
    let status = unsafe {
        (editor.add_command)(
            c"probe.native".as_ptr(),
            c"Probe/Native command".as_ptr(),
            Some(on_command),
            std::ptr::null_mut(),
        )
    };
    if status != PLUGIN_OK {
        return Err(format!("add_command failed with {status}"));
    }
    note("native-load");
    Ok(())
}

export_plugin! {
    name: "probe",
    version: "0.1.0",
    exports: [probe_generation],
    load: on_load,
}
"#;

const PROBE_EDITOR_SOURCE: &str = r#"using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Editor;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Probe;

public static partial class ProbeEditor
{
    [LibraryImport("probe")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial int probe_generation();

    private static void Note(string stage) =>
        System.IO.File.AppendAllText(EVENTS_PATH, stage + " " + probe_generation() + "\n");

    [OnCodeInitializing]
    private static void Initialize()
    {
        EditorCommands.Register(
            new CommandDescriptor("probe.csharp", "CSharp command", "Probe", ""),
            _ => Note("csharp-command"));
        EditorCommands.RegisterMenuItem(new MenuItemDescriptor("Probe/CSharp command", "probe.csharp", 0));
    }

    [OnCodeLoaded]
    private static void Loaded()
    {
        Debug.Log("probe csharp loaded", "Probe");
        Note("csharp-loaded");
    }
}
"#;

#[test]
#[ignore = "requires a logged-in macOS GUI session with Accessibility permission"]
fn mac_ui_native_plugin_editor() {
    if let Some(message) = macos_gui_session_unavailable() {
        panic!("{message}");
    }
    for program in ["osascript", "codesign", "ps"] {
        assert!(
            program_exists(program),
            "missing macOS UI validation helper on PATH: {program}"
        );
    }

    let root = workspace_root().expect("workspace root");
    let artifact_dir = root
        .join("target/acacia-dev/mac-ui-native-plugin-editor")
        .join(std::process::id().to_string());
    let _ = std::fs::remove_dir_all(&artifact_dir);
    std::fs::create_dir_all(&artifact_dir).expect("create artifact dir");
    let events = artifact_dir.join("events.txt");
    let socket = PathBuf::from(format!("/tmp/acacia-plugin-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&socket);

    build_macos_editor_app(&root);
    let app_dir = root.join("target/dev-app.noindex/acacia.app");
    let editor_dll = Bundle::macos(app_dir.join("Contents"))
        .dotnet_dir()
        .join("Acacia.Editor.dll");
    assert!(editor_dll.is_file(), "missing {}", editor_dll.display());

    let staged_project = tempfile::Builder::new()
        .prefix("acacia-mac-plugin-project-")
        .tempdir_in(std::env::temp_dir())
        .expect("create project staging dir");
    let project = staged_project.path().join("probe-project");
    copy_dir_recursive(&root.join("samples/sample-3d-minimal"), &project)
        .expect("stage sample project");
    stage_probe_project(&root, &project, &editor_dll, &events);

    let previous_front = macos_frontmost_process_name();
    let mut app = launch_macos_editor_app(&root, &app_dir, &project, &socket, &artifact_dir);
    wait_for_live_editor(&socket, Duration::from_secs(45));
    let process = app.process_info();
    wait_for_macos_editor_window(&process, Duration::from_secs(45));
    if let Some(previous) = previous_front.as_deref() {
        restore_macos_front(&process, previous);
    }

    // Nothing built the plugin the project opts in to the editor, so opening
    // the project builds it without being asked.
    wait_for_probe_events(
        &socket,
        &events,
        &["native-load 1", "csharp-loaded 1"],
        Duration::from_secs(600),
    );

    let menus = wait_for_probe_menus(&process, &artifact_dir.join("menus-1.txt"));
    click_macos_menu_path(&process, &menus.native);
    click_macos_menu_path(&process, &menus.csharp);
    wait_for_probe_events(
        &socket,
        &events,
        &["native-command 1", "csharp-command 1"],
        Duration::from_secs(30),
    );

    let library = published_probe_library(&project);
    let signature = Command::new("codesign")
        .arg("-dvvv")
        .arg(&library)
        .output()
        .expect("run codesign");
    std::fs::write(
        artifact_dir.join("plugin-signature.txt"),
        [signature.stdout, signature.stderr].concat(),
    )
    .expect("write signature artifact");
    let verified = Command::new("codesign")
        .arg("-v")
        .arg(&library)
        .status()
        .expect("run codesign -v");
    assert!(
        verified.success(),
        "{} has no valid signature",
        library.display()
    );

    write_probe_plugin(&project, 2, &events);
    build_probe(&socket, &artifact_dir, "build-2");
    wait_for_probe_events(
        &socket,
        &events,
        &["native-load 2", "csharp-loaded 2"],
        Duration::from_secs(300),
    );
    let menus = wait_for_probe_menus(&process, &artifact_dir.join("menus-2.txt"));
    click_macos_menu_path(&process, &menus.native);
    click_macos_menu_path(&process, &menus.csharp);
    wait_for_probe_events(
        &socket,
        &events,
        &["native-command 2", "csharp-command 2"],
        Duration::from_secs(30),
    );

    let play = live_value(
        &socket,
        "Acacia.Editor.Window.GameView.Play",
        serde_json::json!({ "action": "enter" }),
    );
    assert_eq!(play["playing"].as_bool(), Some(true), "play state: {play}");
    wait_for_probe_events(
        &socket,
        &events,
        &["runtime-load 2"],
        Duration::from_secs(60),
    );
    let _ = live_value(
        &socket,
        "Acacia.Editor.Window.GameView.Play",
        serde_json::json!({ "action": "stop" }),
    );

    let console = live_value(
        &socket,
        "Acacia.Editor.Session.Console.GetEntries",
        serde_json::json!({}),
    );
    std::fs::write(
        artifact_dir.join("console.json"),
        serde_json::to_string_pretty(&console).unwrap_or_default(),
    )
    .expect("write console artifact");
    std::fs::write(artifact_dir.join("workers.txt"), import_worker_commands())
        .expect("write import worker artifact");

    request_macos_editor_quit(&process);
    assert!(
        app.wait_for_exit(Duration::from_secs(10)),
        "native Quit did not terminate the editor; log: {}",
        app.log_path.display()
    );
}

fn stage_probe_project(root: &Path, project: &Path, editor_dll: &Path, events: &Path) {
    let manifest = acacia_project::manifest::find_project_manifest(std::path::Path::new(&project)).unwrap();
    let text = std::fs::read_to_string(&manifest).expect("read sample manifest");
    let text = text.replace(
        "\"acacia-rendering3d\",",
        "\"acacia-rendering3d\",\n  \"acacia-script-cs\",",
    );
    assert!(text.contains("acacia-script-cs"), "sample manifest moved");
    std::fs::write(
        &manifest,
        format!(
            "{text}\n[native_plugins]\nprobe = {{ path = \"plugins/probe\", importers = false, editor = true }}\n"
        ),
    )
    .expect("write probe manifest");

    let plugin = project.join("plugins/probe");
    std::fs::create_dir_all(plugin.join("src")).expect("create plugin crate");
    let facade = serde_json::to_string(root.join("crates/acacia").to_str().unwrap()).unwrap();
    std::fs::write(
        plugin.join("Cargo.toml"),
        format!(
            "[package]\nname = \"probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [lib]\ncrate-type = [\"cdylib\"]\n\n[dependencies]\n\
             acacia = {{ path = {facade}, default-features = false, features = [\"std\"] }}\n"
        ),
    )
    .expect("write plugin manifest");
    acacia_project::cargo_workspace::write_default(project, &["plugins/probe"])
        .expect("write project workspace");
    // The workspace lock pins every crate acacia needs, so the plugin
    // resolves from the local registry cache.
    std::fs::copy(root.join("Cargo.lock"), project.join("Cargo.lock")).expect("copy lockfile");
    write_probe_plugin(project, 1, events);

    let scripts = project.join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts).expect("create C# folder");
    let editor_dll = editor_dll
        .to_str()
        .unwrap()
        .replace('&', "&amp;")
        .replace('<', "&lt;");
    std::fs::write(
        scripts.join("Probe.csproj"),
        format!(
            "<Project Sdk=\"Acacia.Sdk\"><PropertyGroup><TargetFramework>net10.0</TargetFramework>\
             <AllowUnsafeBlocks>true</AllowUnsafeBlocks></PropertyGroup>\
             <ItemGroup><Reference Include=\"Acacia.Editor\"><HintPath>{editor_dll}</HintPath></Reference></ItemGroup></Project>"
        ),
    )
    .expect("write C# project");
    std::fs::write(
        scripts.join("ProbeEditor.cs"),
        PROBE_EDITOR_SOURCE.replace("EVENTS_PATH", &json_path(events)),
    )
    .expect("write editor C#");
}

fn write_probe_plugin(project: &Path, generation: u32, events: &Path) {
    let source = PROBE_PLUGIN_SOURCE
        .replace("GENERATION_VALUE", &generation.to_string())
        .replace("EVENTS_PATH", &json_path(events));
    std::fs::write(project.join("plugins/probe/src/lib.rs"), source).expect("write plugin source");
}

fn json_path(path: &Path) -> String {
    serde_json::to_string(path.to_str().expect("UTF-8 path")).expect("encode path")
}

/// Ask for a build. The editor may have started one on its own when it saw
/// the edit, and then reports itself busy, which is fine: the events say
/// whether the build that ran was the right one.
fn build_probe(socket: &Path, artifact_dir: &Path, name: &str) {
    let response = live_run(socket, "Acacia.Project.Scripts.Build", serde_json::json!({}))
        .unwrap_or_else(|err| panic!("BuildScripts failed to send: {err}"));
    std::fs::write(artifact_dir.join(format!("{name}.json")), response.to_string())
        .expect("write build response");
}

fn wait_for_probe_events(socket: &Path, events: &Path, expected: &[&str], timeout: Duration) {
    let started = Instant::now();
    loop {
        let seen = std::fs::read_to_string(events).unwrap_or_default();
        if expected
            .iter()
            .all(|event| seen.lines().any(|line| line == *event))
        {
            return;
        }
        if started.elapsed() > timeout {
            let status = live_run(socket, "Acacia.Editor.Session.Status", serde_json::json!({}));
            let console = live_run(
                socket,
                "Acacia.Editor.Session.Console.GetEntries",
                serde_json::json!({}),
            );
            panic!(
                "events {expected:?} never arrived; saw {seen:?}\nstatus={status:?}\nconsole={console:?}"
            );
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

struct ProbeMenus {
    native: Vec<String>,
    csharp: Vec<String>,
}

/// Wait until the menu bar shows both probe commands where their declared
/// `Probe/...` paths place them, and keep the whole menu tree as an artifact.
fn wait_for_probe_menus(process: &MacProcessInfo, artifact: &Path) -> ProbeMenus {
    let started = Instant::now();
    loop {
        let paths = macos_menu_paths(process);
        let find = |label: &str| {
            paths
                .iter()
                .find(|path| path.last().is_some_and(|item| item.contains(label)))
                .cloned()
        };
        if let (Some(native), Some(csharp)) = (find("Native command"), find("CSharp command")) {
            let tree: Vec<String> = paths.iter().map(|path| path.join(" > ")).collect();
            std::fs::write(artifact, tree.join("\n")).expect("write menu artifact");
            assert_eq!(native, ["Probe", "Native command"], "menu tree: {tree:#?}");
            assert_eq!(csharp, ["Probe", "CSharp command"], "menu tree: {tree:#?}");
            return ProbeMenus { native, csharp };
        }
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "probe commands never reached the menu bar; saw {paths:?}"
        );
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Every menu item down to the second submenu level, as the titles leading to
/// it from the menu bar. The Apple menu is skipped. The list is not called
/// `rows`, which System Events takes for its table rows.
fn macos_menu_paths(process: &MacProcessInfo) -> Vec<Vec<String>> {
    let process = applescript_process_selector(process);
    let script = format!(
        r#"
set outputRows to {{}}
tell application "System Events"
tell {process}
    set barItems to menu bar items of menu bar 1
    repeat with barIndex from 2 to count of barItems
        set barItem to item barIndex of barItems
        set topName to name of barItem as text
        try
            repeat with itemRef in menu items of menu 1 of barItem
                set itemName to ""
                try
                    set itemName to name of itemRef as text
                end try
                if itemName is not "missing value" and itemName is not "" then
                    set end of outputRows to topName & tab & itemName
                    try
                        repeat with subRef in menu items of menu 1 of itemRef
                            set subName to name of subRef as text
                            if subName is not "missing value" and subName is not "" then
                                set end of outputRows to topName & tab & itemName & tab & subName
                            end if
                        end repeat
                    end try
                end if
            end repeat
        end try
    end repeat
end tell
end tell
set AppleScript's text item delimiters to linefeed
return outputRows as text
"#
    );
    osascript(&script)
        .expect("read macOS menu tree")
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.split('\t').map(str::to_string).collect())
        .collect()
}

fn click_macos_menu_path(process: &MacProcessInfo, path: &[String]) {
    let quote = |text: &str| format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""));
    let (top, items) = path.split_first().expect("menu path has a top menu");
    let mut target = format!("menu bar item {} of menu bar 1", quote(top));
    for item in items {
        target = format!("menu item {} of menu 1 of {target}", quote(item));
    }
    let process = applescript_process_selector(process);
    let script = format!(
        r#"
tell application "System Events"
tell {process}
    click menu bar item {} of menu bar 1
    click {target}
end tell
end tell
"#,
        quote(top)
    );
    osascript(&script).unwrap_or_else(|err| panic!("click menu {path:?}: {err}"));
}

/// The plugin library the editor published for the project.
fn published_probe_library(project: &Path) -> PathBuf {
    let pointer = acacia_paths::project_cache_dir(project).join("editor-native-plugins/current.json");
    let text = std::fs::read_to_string(&pointer)
        .unwrap_or_else(|err| panic!("read {}: {err}", pointer.display()));
    let value: serde_json::Value = serde_json::from_str(&text).expect("parse current.json");
    let library = value["plugins"]
        .as_array()
        .and_then(|plugins| plugins.iter().find(|plugin| plugin["key"] == "probe"))
        .and_then(|plugin| plugin["library"].as_str())
        .unwrap_or_else(|| panic!("no probe plugin in {text}"));
    pointer.parent().expect("pointer folder").join(library)
}

/// The command lines of every running import worker, to see which copy the
/// editor started.
fn import_worker_commands() -> String {
    let output = Command::new("ps")
        .args(["-axo", "pid=,ppid=,command="])
        .output()
        .expect("run ps");
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| line.contains("acacia-import-worker"))
        .collect::<Vec<_>>()
        .join("\n")
}

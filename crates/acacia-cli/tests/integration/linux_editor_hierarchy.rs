use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::Duration,
};

use acacia_asset::RuntimeRole;
use acacia_build::{
    EnvOverrides,
    build::{BuildOptions, build_project},
    platform::{BuildProfile, TargetPlatform},
};
use acacia_project::native_plugin_features::NativePluginFeatures;
use serde_json::{Value, json};

use super::{
    display::Display,
    process::ProcessGuard,
    support::{
        CargoLockSnapshot, copy_dir_recursive, fixture_root, resolve_import_worker, stage_import_worker_into,
        staging_directory, wait_until, workspace_root,
    },
};

const WORLD_ID: &str = "92000000-0000-4000-8000-000000000001";
const WORLD_ROOT_ID: &str = "92000000-0000-4000-8000-000000000010";
const CAMERA_ID: &str = "92000000-0000-4000-8000-000000000011";
const WORLD_CHILD_ID: &str = "92000000-0000-4000-8000-000000000012";
const SPRITE_ID: &str = "92000000-0000-4000-8000-000000000020";
const WORLD_PATH: &str = "assets/worlds/main.acacia";

const BOOT_TIMEOUT: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(25);
const EXIT_TIMEOUT: Duration = Duration::from_secs(15);

// Computed from editor.css and acacia-editor-theme layout constants at scale 1.0:
// top-bar (36) + dock-shell padding (4) + tab-height (24) + hierarchy toolbar (26) = 90.
const HIERARCHY_LIST_TOP_OFFSET: f64 = 90.0;
const HIERARCHY_ROW_HEIGHT: f64 = 20.0;
// Horizontal offset inside the left dock leaf (~290px wide on 1280px output),
// safely right of disclosure chevrons (<= 48px at depth 1).
const HIERARCHY_ROW_X_OFFSET: f64 = 120.0;

struct BuiltEditor {
    executable: PathBuf,
    bundle_dir: PathBuf,
    import_worker: PathBuf,
}

fn ensure_editor_built() -> &'static BuiltEditor {
    static BUILD_LOCK: Mutex<()> = Mutex::new(());
    static BUILT: OnceLock<BuiltEditor> = OnceLock::new();
    let _guard = BUILD_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    BUILT.get_or_init(|| {
        let workspace = workspace_root();
        let cargo_lock = CargoLockSnapshot::capture(&workspace);
        let import_worker = resolve_import_worker(Path::new(env!("CARGO_BIN_EXE_acacia")));
        let bundle_dir = workspace.join("target/acacia-dev/editor-app-hierarchy-test");
        let target = TargetPlatform::detect_native_host().expect("desktop Linux target");
        let options = BuildOptions {
            import_worker: Some(import_worker.clone()),
            bundle_dir: Some(bundle_dir.clone()),
            native_plugin_features: [(
                "editor-app".to_owned(),
                NativePluginFeatures {
                    default_features: false,
                    features: vec![
                        "editor-package-acacia-editor".to_owned(),
                        "editor-package-acacia-input".to_owned(),
                        "editor-package-acacia-rendering".to_owned(),
                        "editor-package-acacia-ui".to_owned(),
                        "editor-package-acacia-window".to_owned(),
                    ],
                },
            )]
            .into(),
            overrides: EnvOverrides::read(|name| std::env::var_os(name)),
            ..Default::default()
        };
        let output = build_project(
            &workspace.join("crates/acacia-editor-app"),
            BuildProfile::Dev,
            target,
            RuntimeRole::Client,
            options,
        )
        .expect("build acacia-editor-app binary");
        cargo_lock.assert_unchanged();
        let app_dir = output.bundle_entry();
        let executable = output
            .bundle_executable()
            .expect("a desktop build has a bundled executable");
        assert!(
            executable.is_file(),
            "missing built editor executable at {}",
            executable.display()
        );
        stage_import_worker_into(&import_worker, &app_dir);
        BuiltEditor {
            executable,
            bundle_dir: app_dir,
            import_worker,
        }
    })
}

fn control_request(socket: &Path, api: &str, arguments: Value) -> Value {
    let mut stream = UnixStream::connect(socket)
        .unwrap_or_else(|error| panic!("connect editor socket {}: {error}", socket.display()));
    stream.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    let payload = json!({ "api": api, "arguments": arguments }).to_string();
    stream.write_all(payload.as_bytes()).unwrap();
    stream.write_all(b"\n").unwrap();
    stream.flush().unwrap();
    let mut line = String::new();
    let mut reader = BufReader::new(stream);
    reader.read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap_or_else(|error| panic!("invalid JSON response {line:?}: {error}"))
}

fn control_call(socket: &Path, operation: &str, arguments: Value) -> Result<Value, String> {
    let submitted = control_request(
        socket,
        "agentic.run",
        json!({ "operation": operation, "args": arguments }),
    );
    if !submitted["error"].is_null() {
        return Err(format!("editor request {operation} failed: {submitted}"));
    }
    let mut job = submitted["value"].clone();
    let job_id = job["jobId"].clone();
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while matches!(job["status"].as_str(), Some("queued" | "running")) {
        if std::time::Instant::now() >= deadline {
            return Err(format!("editor request {operation} timed out: {job}"));
        }
        std::thread::sleep(Duration::from_millis(10));
        let observed = control_request(socket, "agentic.observe", json!({ "jobId": job_id }));
        if !observed["error"].is_null() {
            return Err(format!("observe {operation} failed: {observed}"));
        }
        job = observed["value"]["job"].clone();
    }
    if job["status"] != "succeeded" {
        return Err(format!("editor request {operation} failed: {job}"));
    }
    Ok(job["result"]["value"].clone())
}

fn control_success(socket: &Path, operation: &str, arguments: Value) -> Value {
    control_call(socket, operation, arguments).unwrap_or_else(|error| panic!("{error}"))
}

fn snapshot(socket: &Path) -> Value {
    control_success(socket, "Acacia.Editor.Headless.Snapshot", json!({}))
}

fn startup_ready(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "json")
            && let Ok(text) = fs::read_to_string(&path)
            && let Ok(parsed) = serde_json::from_str::<Value>(&text)
            && parsed["verdict"]["kind"] == "ready"
        {
            return true;
        }
    }
    false
}

struct RunningEditor {
    project: PathBuf,
    display: Display,
    process: ProcessGuard,
    socket: PathBuf,
    _socket_dir: tempfile::TempDir,
    _staged: tempfile::TempDir,
}

impl RunningEditor {
    fn launch(test_name: &str) -> Self {
        let built = ensure_editor_built();
        let staged = staging_directory(test_name);
        let socket_dir = tempfile::tempdir().expect("editor control socket dir");
        let project = staged.path().join("c9_hierarchy_ui");
        copy_dir_recursive(&fixture_root("c9_hierarchy_ui"), &project);
        let project = project.canonicalize().expect("canonical project root");
        let logs_dir = staged.path().join("logs");
        let startup_dir = staged.path().join("startup");
        fs::create_dir_all(&logs_dir).unwrap();
        fs::create_dir_all(&startup_dir).unwrap();
        let socket = socket_dir.path().join("editor.sock");

        let display = Display::start_with_bus(&logs_dir, 1280, 720);
        let args = [
            project.as_os_str().to_owned(),
            std::ffi::OsString::from(format!("--serve={}", socket.display())),
        ];
        let vars = [
            ("ACACIA_EDITOR_STARTUP_DIR", startup_dir.display().to_string()),
            ("ACACIA_IMPORT_WORKER_PATH", built.import_worker.display().to_string()),
            ("RUST_LOG", "info".to_owned()),
        ];
        let mut process = display.spawn_with_args(
            &built.executable,
            &args,
            &built.bundle_dir,
            &logs_dir,
            "acacia-editor",
            &vars,
        );

        wait_until(BOOT_TIMEOUT, POLL_INTERVAL, || {
            if let Some(status) = process.try_wait() {
                panic!("acacia-editor exited before ready: {status}\n{}", process.logs());
            }
            socket.exists() && startup_ready(&startup_dir)
        });

        wait_until(BOOT_TIMEOUT, POLL_INTERVAL, || {
            control_call(&socket, "Acacia.Editor.Headless.Snapshot", json!({}))
                .is_ok_and(|value| value["nodes"].as_array().is_some_and(|nodes| nodes.len() == 4))
        });

        Self {
            project,
            display,
            process,
            socket,
            _socket_dir: socket_dir,
            _staged: staged,
        }
    }

    fn row_point(&self, row_index: usize, fraction_y: f64) -> [f64; 2] {
        let geom = self.display.wait_window_client_geometry("c9-hierarchy-ui", 1200.0);
        let x = geom[0] + HIERARCHY_ROW_X_OFFSET;
        let y = geom[1] + HIERARCHY_LIST_TOP_OFFSET + (row_index as f64 + fraction_y) * HIERARCHY_ROW_HEIGHT;
        [x, y]
    }

    fn close_and_assert_clean(&mut self) {
        self.display.close_window("c9-hierarchy-ui");
        let status = self
            .process
            .wait_timeout(EXIT_TIMEOUT)
            .unwrap_or_else(|| panic!("editor did not exit cleanly\n{}", self.process.logs()));
        assert_eq!(
            status.code(),
            Some(0),
            "editor exited non-zero ({status})\n{}",
            self.process.logs()
        );
        self.process.assert_no_surface_errors();
    }
}

fn find_node<'a>(snap: &'a Value, id: &str) -> &'a Value {
    snap["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["node"] == id)
        .unwrap_or_else(|| panic!("missing node {id} in snapshot {snap}"))
}

fn assert_initial_world(snap: &Value) {
    assert_eq!(snap["nodes"].as_array().unwrap().len(), 4, "{snap}");
    let world = find_node(snap, WORLD_ROOT_ID);
    assert_eq!(world["name"], "World");
    assert_eq!(world["parent"], Value::Null);
    assert_eq!(world["siblingIndex"], 0);

    let sprite = find_node(snap, SPRITE_ID);
    assert_eq!(sprite["name"], "Sprite");
    assert_eq!(sprite["parent"], Value::Null);
    assert_eq!(sprite["siblingIndex"], 1);

    let camera = find_node(snap, CAMERA_ID);
    assert_eq!(camera["name"], "Camera");
    assert_eq!(camera["parent"], WORLD_ROOT_ID);
    assert_eq!(camera["siblingIndex"], 0);

    let child = find_node(snap, WORLD_CHILD_ID);
    assert_eq!(child["name"], "World Child");
    assert_eq!(child["parent"], WORLD_ROOT_ID);
    assert_eq!(child["siblingIndex"], 1);
}

#[test]
#[ignore = "builds and launches shipped editor on virtual Wayland with real GPU and EIS pointer input"]
fn dragging_child_before_parent_promotes_it_to_ordered_root() {
    let Some(_gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut editor = RunningEditor::launch("linux-editor-hierarchy-promote");
    let before = snapshot(&editor.socket);
    assert_initial_world(&before);
    assert_eq!(before["selectedNodeId"], "");
    assert_eq!(before["isWorldDirty"], false);
    assert_eq!(before["canUndo"], false);

    let baseline_entries = control_success(
        &editor.socket,
        "Acacia.Editor.Diagnostics.EditorConsole.GetEntries",
        json!({}),
    )
    .as_array()
    .unwrap()
    .clone();
    let since_seq = baseline_entries
        .iter()
        .filter_map(|entry| entry["sequence"].as_u64())
        .max()
        .unwrap_or(0);

    // Row 1 is Camera; row 0 upper edge (< 0.33) is Before World.
    let from = editor.row_point(1, 0.5);
    let to = editor.row_point(0, 0.15);
    editor.display.drag_pointer_abs("c9-hierarchy-ui", from, to);

    wait_until(Duration::from_secs(10), POLL_INTERVAL, || {
        let after = snapshot(&editor.socket);
        let camera = find_node(&after, CAMERA_ID);
        camera["parent"].is_null() && camera["siblingIndex"] == 0
    });

    let after = snapshot(&editor.socket);
    let camera = find_node(&after, CAMERA_ID);
    assert_eq!(camera["parent"], Value::Null);
    assert_eq!(camera["siblingIndex"], 0);
    let world = find_node(&after, WORLD_ROOT_ID);
    assert_eq!(world["parent"], Value::Null);
    assert_eq!(world["siblingIndex"], 1);
    let child = find_node(&after, WORLD_CHILD_ID);
    assert_eq!(child["parent"], WORLD_ROOT_ID);
    assert_eq!(child["siblingIndex"], 1);
    let sprite = find_node(&after, SPRITE_ID);
    assert_eq!(sprite["parent"], Value::Null);
    assert_eq!(sprite["siblingIndex"], 2);

    assert_eq!(after["selectedNodeId"], CAMERA_ID);
    assert_eq!(after["selectedNodeName"], "Camera");
    assert_eq!(after["inspectorTargetId"], CAMERA_ID);
    assert_eq!(after["inspectorTargetType"], "node");
    assert_eq!(after["inspectorSelectionCount"], 1);
    assert_eq!(after["isWorldDirty"], true);
    assert_eq!(after["isProjectDirty"], true);
    assert_eq!(after["canUndo"], true);
    assert_eq!(after["canRedo"], false);
    assert_eq!(after["undoLabel"], "Move Camera");

    let selected = control_success(&editor.socket, "Acacia.Editor.World.Selection.Nodes", json!({}));
    assert_eq!(selected, json!([CAMERA_ID]));

    let world_children = control_success(
        &editor.socket,
        "Acacia.Editor.World.WorldNodes.GetChildren",
        json!({ "node": WORLD_ROOT_ID }),
    );
    let world_children = world_children.as_array().unwrap();
    assert_eq!(world_children.len(), 1);
    assert_eq!(world_children[0]["node"], WORLD_CHILD_ID);
    assert_eq!(world_children[0]["siblingIndex"], 1);

    let entries = control_success(
        &editor.socket,
        "Acacia.Editor.Diagnostics.EditorConsole.GetEntries",
        json!({ "since": since_seq }),
    )
    .as_array()
    .unwrap()
    .clone();
    assert!(
        !entries
            .iter()
            .any(|entry| matches!(entry["level"].as_str(), Some("Warn" | "Error"))),
        "successful drag emitted failure console entries: {entries:?}"
    );

    control_success(
        &editor.socket,
        "Acacia.Editor.World.WorldDocument.Save",
        json!({ "id": WORLD_PATH }),
    );
    let saved = fs::read_to_string(editor.project.join(WORLD_PATH)).unwrap();
    let parsed: acacia_node::NodeFile = toml::from_str(&saved).expect("parse saved world file");
    assert_eq!(parsed.header.id.to_string(), WORLD_ID);
    let camera_saved = parsed.nodes.iter().find(|n| n.id.to_string() == CAMERA_ID).unwrap();
    assert!(camera_saved.parent.is_none());
    assert_eq!(camera_saved.order, 0);

    editor.close_and_assert_clean();
}

#[test]
#[ignore = "builds and launches shipped editor on virtual Wayland with real GPU and EIS pointer input"]
fn mixed_dimension_hierarchy_drop_is_rejected_atomically() {
    let Some(_gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut editor = RunningEditor::launch("linux-editor-hierarchy-mixed");
    let before_disk = fs::read(editor.project.join(WORLD_PATH)).unwrap();

    control_success(
        &editor.socket,
        "Acacia.Editor.World.Selection.Set",
        json!({ "node": SPRITE_ID }),
    );
    let before = snapshot(&editor.socket);
    assert_initial_world(&before);
    assert_eq!(before["selectedNodeId"], SPRITE_ID);
    assert_eq!(before["selectedNodeName"], "Sprite");
    assert_eq!(before["undoLabel"], "Select node Sprite");
    assert_eq!(before["isWorldDirty"], false);

    let baseline_entries = control_success(
        &editor.socket,
        "Acacia.Editor.Diagnostics.EditorConsole.GetEntries",
        json!({}),
    )
    .as_array()
    .unwrap()
    .clone();
    let since_seq = baseline_entries
        .iter()
        .filter_map(|entry| entry["sequence"].as_u64())
        .max()
        .unwrap_or(0);

    // Row 3 is Sprite (2D); row 0 center (0.50) is Inside World (3D).
    let from = editor.row_point(3, 0.5);
    let to = editor.row_point(0, 0.5);
    editor.display.drag_pointer_abs("c9-hierarchy-ui", from, to);

    let mut appended = Vec::new();
    wait_until(Duration::from_secs(10), POLL_INTERVAL, || {
        let entries: Vec<Value> = control_success(
            &editor.socket,
            "Acacia.Editor.Diagnostics.EditorConsole.GetEntries",
            json!({ "since": since_seq }),
        )
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| matches!(entry["level"].as_str(), Some("Warn" | "Error")))
        .cloned()
        .collect();
        if entries.len() >= 2 {
            appended = entries;
            true
        } else {
            false
        }
    });

    assert_eq!(appended.len(), 2, "expected Warn and Error entries: {appended:?}");
    let warn = &appended[0];
    let error = &appended[1];
    assert_eq!(warn["level"], "Warn");
    assert_eq!(warn["source"], "world nodes");
    let warn_msg = warn["message"].as_str().unwrap();
    for expected in [
        "Sprite",
        WORLD_ROOT_ID,
        "2D",
        "3D",
        "2D and 3D nodes cannot parent each other",
    ] {
        assert!(warn_msg.contains(expected), "warn missing {expected:?}: {warn_msg}");
    }

    assert_eq!(error["level"], "Error");
    assert_eq!(error["source"], "world nodes");
    assert_eq!(
        error["message"],
        format!(
            "Move failed: cannot reparent {SPRITE_ID} (2D) under {WORLD_ROOT_ID} \
             (3D): 2D and 3D nodes cannot parent each other"
        )
    );

    let after = snapshot(&editor.socket);
    assert_initial_world(&after);
    assert_eq!(after["nodes"], before["nodes"]);
    assert_eq!(after["selectedNodeId"], SPRITE_ID);
    assert_eq!(after["selectedNodeName"], "Sprite");
    assert_eq!(after["inspectorTargetId"], SPRITE_ID);
    assert_eq!(after["inspectorTargetType"], "node");
    assert_eq!(after["inspectorSelectionCount"], 1);
    assert_eq!(after["isWorldDirty"], false);
    assert_eq!(after["isProjectDirty"], false);
    assert_eq!(after["canUndo"], true);
    assert_eq!(after["canRedo"], false);
    assert_eq!(after["undoLabel"], "Select node Sprite");

    let transform_2d = control_success(
        &editor.socket,
        "Acacia.Editor.World.WorldNodes.GetTransform2D",
        json!({ "node": SPRITE_ID }),
    );
    assert_eq!(transform_2d["position"], json!([32.0, 16.0]));

    let after_disk = fs::read(editor.project.join(WORLD_PATH)).unwrap();
    assert_eq!(after_disk, before_disk);

    editor.close_and_assert_clean();
}

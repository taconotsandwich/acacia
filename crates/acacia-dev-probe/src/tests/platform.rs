#[test]
#[ignore = "requires a logged-in macOS GUI session"]
fn mac_ui_preflight() {
    if let Some(message) = macos_gui_session_unavailable() {
        panic!("{message}");
    }
    for program in ["open", "osascript", "screencapture"] {
        assert!(
            program_exists(program),
            "missing macOS UI validation helper on PATH: {program}"
        );
    }
}

// The native surface only: signed-bundle launch, window, menu bar, file dialog,
// control socket, accessibility, and quit. Everything here is driven through
// System Events against the spawned pid, so the smoke shares the machine with
// whoever is using it -- no synthesized input, no activation.
#[test]
#[ignore = "requires a logged-in macOS GUI session with Accessibility permission"]
fn mac_ui_native_editor_smoke() {
    if let Some(message) = macos_gui_session_unavailable() {
        panic!("{message}");
    }
    for program in ["osascript", "screencapture"] {
        assert!(
            program_exists(program),
            "missing macOS UI validation helper on PATH: {program}"
        );
    }

    let root = workspace_root().expect("workspace root");
    let staged_project = tempfile::Builder::new()
        .prefix("acacia-mac-ui-project-")
        .tempdir_in(std::env::temp_dir())
        .expect("create mac UI smoke project staging dir");
    let source_project = root.join("samples/sample-3d-minimal");
    let project = staged_project.path().join("sample-3d-minimal");
    copy_dir_recursive(&source_project, &project)
        .expect("stage scaffold project outside macOS protected user folders");
    let artifact_dir = root
        .join("target/acacia-dev/mac-ui-native-editor-smoke")
        .join(std::process::id().to_string());
    let _ = std::fs::remove_dir_all(&artifact_dir);
    std::fs::create_dir_all(&artifact_dir).expect("create mac UI smoke artifact dir");
    let socket = PathBuf::from(format!("/tmp/acacia-ui-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&socket);

    build_macos_editor_app(&root);
    let app_dir = root.join("target/dev-app.noindex/acacia.app");
    assert!(app_dir.is_dir(), "missing app bundle {}", app_dir.display());
    let previous_front = macos_frontmost_process_name();
    let mut app = launch_macos_editor_app(&root, &app_dir, &project, &socket, &artifact_dir);

    wait_for_live_editor(&socket, Duration::from_secs(45));
    let process = app.process_info();
    let window = wait_for_macos_editor_window(&process, Duration::from_secs(45));
    if let Some(previous) = previous_front.as_deref() {
        restore_macos_front(&process, previous);
    }
    assert!(
        window.width >= 640.0 && window.height >= 480.0,
        "native window is too small: {window:?}"
    );

    let menus = macos_menu_bar_items(&process);
    for expected in ["File", "Edit", "Window"] {
        assert!(
            menus.iter().any(|menu| menu == expected),
            "native menu bar missing {expected:?}; saw {menus:?}"
        );
    }

    let screenshot = artifact_dir.join("native-window.png");
    capture_macos_screenshot(&screenshot);
    assert!(
        std::fs::metadata(&screenshot)
            .map(|metadata| metadata.len() > 0)
            .unwrap_or(false),
        "screenshot artifact was not written: {}",
        screenshot.display()
    );

    let accessibility_tree = macos_accessibility_tree(&process);
    assert!(
        !accessibility_tree.trim().is_empty(),
        "accessibility tree dump was empty for process {:?}",
        process
    );
    std::fs::write(
        artifact_dir.join("accessibility-tree.txt"),
        accessibility_tree,
    )
    .expect("write accessibility tree artifact");

    open_and_cancel_macos_file_dialog(&process);

    let selected = live_value(
        &socket,
        "Acacia.Editor.Window.Dock.SelectPanel",
        serde_json::json!({ "panel": "game-view" }),
    );
    assert_eq!(selected["panel"].as_str(), Some("game-view"));

    let snapshot = live_value(
        &socket,
        "Acacia.Editor.Session.Snapshot",
        serde_json::json!({}),
    );
    let project_path = snapshot["projectPath"].as_str().unwrap_or_default();
    let expected_project = project.canonicalize().unwrap_or_else(|_| project.clone());
    let actual_project = Path::new(project_path)
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from(project_path));
    assert!(
        actual_project == expected_project,
        "native editor opened unexpected project: expected {}, snapshot={snapshot}",
        expected_project.display()
    );

    let build_response = live_run(&socket, "Acacia.Project.Scripts.Build", serde_json::json!({}))
        .unwrap_or_else(|err| panic!("BuildScripts failed to send: {err}"));
    if build_response["status"] != "succeeded" {
        let jobs = live_value(
            &socket,
            "Acacia.Editor.Session.Jobs.List",
            serde_json::json!({}),
        );
        let console = live_value(
            &socket,
            "Acacia.Editor.Session.Console.GetEntries",
            serde_json::json!({}),
        );
        panic!(
            "BuildScripts failed before native play validation: \
             response={build_response} snapshot={snapshot} jobs={jobs} console={console}"
        );
    }
    // The sample enables no C# scripting package, so the editor must report that
    // there is nothing to build rather than queue a job. Script building belongs
    // to acacia-script-cs and never runs behind the user's back.
    let build = build_response["result"]["value"].clone();
    assert!(
        build["jobId"].is_null(),
        "BuildScripts queued a job for a project without C# scripting: {build}"
    );

    let play = live_value(
        &socket,
        "Acacia.Editor.Window.GameView.Play",
        serde_json::json!({ "action": "enter" }),
    );
    assert_eq!(play["playing"].as_bool(), Some(true), "play state: {play}");
    assert_eq!(play["active"].as_bool(), Some(true), "play state: {play}");

    // The staged sample authors no scripts, so its play session installs no input resource.
    // The injected-key path is covered headlessly by the `coreclr.input-injection` step.

    let _ = live_value(
        &socket,
        "Acacia.Editor.Window.GameView.Play",
        serde_json::json!({ "action": "stop" }),
    );

    request_macos_editor_quit(&process);
    assert!(
        app.wait_for_exit(Duration::from_secs(10)),
        "native Quit did not terminate the editor; log: {}",
        app.log_path.display()
    );
}

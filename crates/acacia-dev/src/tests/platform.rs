#[test]
#[ignore = "requires a live Linux KDE graphical session"]
fn linux_ui_preflight() {
    if let Some(message) = linux_kde_session_unavailable() {
        panic!("{message}");
    }
    for program in [
        "dbus-run-session",
        "gdbus",
        "busctl",
        "spectacle",
        "import",
        "xdotool",
    ] {
        assert!(
            program_exists(program),
            "missing Linux UI validation helper on PATH: {program}"
        );
    }
}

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
    let source_project = root.join("samples/3d-minimal");
    let project = staged_project.path().join("3d-minimal");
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
    let app_dir = root.join("target/dev-app/acacia.app");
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
        serde_json::json!({
            "api": "Acacia.Editor.Dock.SelectPanel",
            "arguments": { "panel": "game-view" }
        }),
    );
    assert_eq!(selected["panel"].as_str(), Some("game-view"));

    let snapshot = live_value(
        &socket,
        serde_json::json!({ "api": "Acacia.Editor.Headless.Snapshot", "arguments": {} }),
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

    let build_request =
        serde_json::json!({ "api": "Acacia.Editor.Build.BuildScripts", "arguments": {} });
    let build_response = live_request(&socket, &build_request)
        .unwrap_or_else(|err| panic!("live request failed to send {build_request}: {err}"));
    if !build_response["error"].is_null() {
        let jobs = live_value(
            &socket,
            serde_json::json!({ "api": "Acacia.Editor.Session.Jobs.List", "arguments": {} }),
        );
        let console = live_value(
            &socket,
            serde_json::json!({ "api": "Acacia.Editor.Diagnostics.EditorConsole.GetEntries", "arguments": {} }),
        );
        panic!(
            "BuildScripts failed before native play validation: request={build_request} \
             response={build_response} snapshot={snapshot} jobs={jobs} console={console}"
        );
    }
    // The sample enables no C# scripting package, so the editor must report that
    // there is nothing to build rather than queue a job. Script building belongs
    // to acacia-script-cs and never runs behind the user's back.
    let build = build_response["value"].clone();
    assert!(
        build["jobId"].is_null(),
        "BuildScripts queued a job for a project without C# scripting: {build}"
    );

    let play = live_value(
        &socket,
        serde_json::json!({
            "api": "Acacia.Editor.GameView.Play",
            "arguments": { "action": "enter" }
        }),
    );
    assert_eq!(play["playing"].as_bool(), Some(true), "play state: {play}");
    assert_eq!(play["active"].as_bool(), Some(true), "play state: {play}");

    // The play session is live in the bundled app: the input chain it feeds is
    // covered headlessly, so this only confirms the backend came up under the
    // real bundle rather than asserting any held input.
    let play_state = live_value(
        &socket,
        serde_json::json!({ "api": "Acacia.Editor.GameView.InputState", "arguments": {} }),
    );
    assert_eq!(
        play_state["playing"].as_bool(),
        Some(true),
        "input state: {play_state}"
    );
    assert_eq!(
        play_state["active"].as_bool(),
        Some(true),
        "input state: {play_state}"
    );

    let _ = live_value(
        &socket,
        serde_json::json!({
            "api": "Acacia.Editor.GameView.Play",
            "arguments": { "action": "stop" }
        }),
    );

    request_macos_editor_quit(&process);
    assert!(
        app.wait_for_exit(Duration::from_secs(10)),
        "native Quit did not terminate the editor; log: {}",
        app.log_path.display()
    );
}

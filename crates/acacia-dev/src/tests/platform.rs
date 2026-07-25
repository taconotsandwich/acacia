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

#[test]
#[ignore = "requires a logged-in macOS GUI session with Accessibility/Input Monitoring permission"]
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
    let mut app = launch_macos_editor_app(&root, &app_dir, &project, &socket, &artifact_dir);

    wait_for_live_editor(&socket, Duration::from_secs(45));
    let process = app.process_info();
    let window = wait_for_macos_editor_window(&process, Duration::from_secs(45));
    activate_macos_process(&process);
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
    let build = build_response["value"].clone();
    let job_id = build["jobId"]
        .as_u64()
        .unwrap_or_else(|| panic!("BuildScripts did not return a job id: {build}"));
    wait_for_editor_job(&socket, job_id, Duration::from_secs(180));

    let play = live_value(
        &socket,
        serde_json::json!({
            "api": "Acacia.Editor.GameView.Play",
            "arguments": { "action": "enter" }
        }),
    );
    assert_eq!(play["playing"].as_bool(), Some(true), "play state: {play}");
    assert_eq!(play["active"].as_bool(), Some(true), "play state: {play}");

    activate_macos_process(&process);
    let point = window.game_view_stage_point();
    let mut input_guard = MacInputGuard::default();
    macos_mouse_move(point.0, point.1);
    macos_mouse_down(point.0, point.1);
    input_guard.mouse_down = Some(point);
    std::thread::sleep(Duration::from_millis(250));

    let pointer_state = live_value(
        &socket,
        serde_json::json!({ "api": "Acacia.Editor.GameView.InputState", "arguments": {} }),
    );
    assert_eq!(
        pointer_state["active"].as_bool(),
        Some(true),
        "input state: {pointer_state}"
    );
    assert_json_array_contains(
        &pointer_state["mouseHeld"],
        "Mouse/LeftButton",
        "native mouse down did not reach Game View input",
    );
    let mouse_position = json_number_pair(&pointer_state["mousePosition"])
        .unwrap_or_else(|| panic!("invalid mouse position: {pointer_state}"));
    assert!(
        mouse_position.0 > 0.0 && mouse_position.1 > 0.0,
        "native pointer produced invalid runtime position: {pointer_state}"
    );

    macos_key_down(MAC_KEY_W);
    input_guard.key_down = Some(MAC_KEY_W);
    std::thread::sleep(Duration::from_millis(250));
    let key_state = live_value(
        &socket,
        serde_json::json!({ "api": "Acacia.Editor.GameView.InputState", "arguments": {} }),
    );
    assert_json_array_contains(
        &key_state["keyboardHeld"],
        "Keyboard/W",
        "native key down did not reach Game View input",
    );

    input_guard.release_all();
    let _ = live_value(
        &socket,
        serde_json::json!({
            "api": "Acacia.Editor.GameView.Play",
            "arguments": { "action": "stop" }
        }),
    );

    activate_macos_process(&process);
    macos_key_chord(&[MAC_MOD_COMMAND], MAC_KEY_Q);
    assert!(
        app.wait_for_exit(Duration::from_secs(10)),
        "native Command-Q did not terminate the editor; log: {}",
        app.log_path.display()
    );
}

#[test]
fn edit_node_asset_node_field_journaled_rewrites_node_file() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let node_id = Uuid::from_u128(0x2222);
    let node_file = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x1111),
            name: "Card".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: node_id,
            name: "Card".into(),
            order: 0,
            parent: None,
            dimension: Some("general".into()),
            transform_3d: None,
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    };
    let path = write_node_asset(&service, &mut state, "card", &node_file).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();
    let file = project_dir.join(&path);

    let operation = edit_node_asset_node_field_journaled(
        &service,
        &mut state,
        &asset_id,
        &node_id.to_string(),
        "name",
        "Renamed Card",
    )
    .unwrap();

    assert!(operation.has_effect());
    let edited = std::fs::read_to_string(&file).unwrap();
    assert!(edited.contains("name = \"Renamed Card\""));

    operation.undo(&service).unwrap();
    assert!(std::fs::read_to_string(&file)
        .unwrap()
        .contains("name = \"Card\""));

    operation.redo(&service).unwrap();
    assert!(std::fs::read_to_string(&file)
        .unwrap()
        .contains("name = \"Renamed Card\""));
}

#[test]
fn edit_node_asset_node_field_rejects_noncanonical_registry_type() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let node_id = Uuid::from_u128(0x2222);
    let node_file = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x1111),
            name: "Card".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: node_id,
            name: "Card".into(),
            order: 0,
            parent: None,
            dimension: Some("general".into()),
            transform_3d: None,
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    };
    let relative_path = "assets/node-assets/card.acacia";
    let node_path = project_dir.join(relative_path);
    std::fs::create_dir_all(node_path.parent().unwrap()).unwrap();
    write_node_file(&node_path, &node_file).unwrap();
    let mut registry = AssetRegistry::new();
    let asset_id = test_importer_catalog("node", "acacia", ImportStage::Source)
        .register_imported_source(
            &mut registry,
            relative_path,
            "acacia.uicore.compileduidocument",
        )
        .unwrap();
    write_test_registry(&project_dir, &registry);

    let result = edit_node_asset_node_field_journaled(
        &service,
        &mut state,
        &asset_id.to_string(),
        &node_id.to_string(),
        "name",
        "Renamed Card",
    );

    assert!(matches!(
        result,
        Err(EditorProjectError::NotEditableNodeAsset(id)) if id == asset_id.to_string()
    ));
    assert!(std::fs::read_to_string(node_path)
        .unwrap()
        .contains("name = \"Card\""));
}

#[test]
#[cfg(feature = "editor-package-acacia-ui")]
fn edit_ui_document_element_field_journaled_rewrites_markup() {
    let temp = tempfile::tempdir().unwrap();
    write_ui_test_project_manifest(temp.path());
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    let service = project_import_service_for_project(temp.path()).unwrap();
    let path = create_ui_document_asset(&service, &mut state, "hud").unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();
    let file = temp.path().join(&path);

    let operation = edit_ui_document_element_field_journaled(
        &service, &mut state, &asset_id, "button", "text", "Play",
    )
    .unwrap();

    assert!(operation.has_effect());
    let edited = std::fs::read_to_string(&file).unwrap();
    assert!(edited.contains(">Play</button>"));
    assert!(edited.contains("data-acacia-id=\"button\""));

    operation.undo(&service).unwrap();
    assert!(std::fs::read_to_string(&file)
        .unwrap()
        .contains(">Click</button>"));

    operation.redo(&service).unwrap();
    assert!(std::fs::read_to_string(&file)
        .unwrap()
        .contains(">Play</button>"));
}

/// A UIDocument authoring fixture that exercises the fidelity gate: a doctype, a
/// comment, an inline `<style>` block, and a small nested tree. Element ops must
/// keep every byte outside their own splice identical.
const UI_ELEMENT_FIXTURE: &str = "<!doctype html>\n<!-- hud authoring fixture -->\n<html>\n  <head>\n    <style>\n      #panel-root { padding: 12px; }\n      .row { display: flex; }\n    </style>\n  </head>\n  <body>\n    <panel data-acacia-id=\"panel-root\" id=\"panel-root\" class=\"root\">\n      <label data-acacia-id=\"title\" class=\"row\">Title</label>\n      <button data-acacia-id=\"start\">Start</button>\n      <button data-acacia-id=\"quit\">Quit</button>\n    </panel>\n  </body>\n</html>\n";

#[cfg(feature = "editor-package-acacia-ui")]
fn project_with_ui_fixture() -> (
    tempfile::TempDir,
    EditorState,
    acacia_import::ProjectImportService,
    String,
    PathBuf,
) {
    let temp = tempfile::tempdir().unwrap();
    write_ui_test_project_manifest(temp.path());
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    let service = project_import_service_for_project(temp.path()).unwrap();
    let path = create_ui_document_asset(&service, &mut state, "hud").unwrap();
    let file = temp.path().join(&path);
    std::fs::write(&file, UI_ELEMENT_FIXTURE).unwrap();
    refresh_project_assets(&service, &mut state).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();
    (temp, state, service, asset_id, file)
}

#[test]
#[cfg(feature = "editor-package-acacia-ui")]
fn move_ui_document_element_journaled_reorders_and_restores_exact_bytes() {
    let (_temp, mut state, service, asset_id, file) = project_with_ui_fixture();
    let before = std::fs::read(&file).unwrap();

    let operation = move_ui_document_element_journaled(
        &service,
        &mut state,
        &asset_id,
        "quit",
        "start",
        InsertPosition::Before,
    )
    .unwrap();
    assert!(operation.has_effect());

    let after = std::fs::read_to_string(&file).unwrap();
    // quit now precedes start, and the prolog + inline style are untouched.
    let quit_at = after.find("data-acacia-id=\"quit\"").unwrap();
    let start_at = after.find("data-acacia-id=\"start\"").unwrap();
    assert!(quit_at < start_at);
    assert!(after.starts_with("<!doctype html>\n<!-- hud authoring fixture -->"));
    assert!(after.contains("#panel-root { padding: 12px; }"));

    operation.undo(&service).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), before);
    operation.redo(&service).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), after);
}

#[test]
#[cfg(feature = "editor-package-acacia-ui")]
fn move_ui_document_element_into_own_subtree_is_rejected() {
    let (_temp, mut state, service, asset_id, file) = project_with_ui_fixture();
    let before = std::fs::read(&file).unwrap();

    let error = move_ui_document_element_journaled(
        &service,
        &mut state,
        &asset_id,
        "panel-root",
        "title",
        InsertPosition::Into,
    )
    .unwrap_err();
    assert!(matches!(error, EditorProjectError::UiDocument(_)));
    // A rejected move leaves the file byte-identical.
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

#[test]
#[cfg(feature = "editor-package-acacia-ui")]
fn delete_ui_document_element_journaled_removes_only_its_line() {
    let (_temp, mut state, service, asset_id, file) = project_with_ui_fixture();
    let before = std::fs::read_to_string(&file).unwrap();

    let operation =
        delete_ui_document_element_journaled(&service, &mut state, &asset_id, "start").unwrap();
    assert!(operation.has_effect());

    let after = std::fs::read_to_string(&file).unwrap();
    let deleted_line = "      <button data-acacia-id=\"start\">Start</button>\n";
    assert_eq!(before.replace(deleted_line, ""), after);

    operation.undo(&service).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    operation.redo(&service).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), after);
}

#[test]
#[cfg(feature = "editor-package-acacia-ui")]
fn duplicate_ui_document_element_journaled_inserts_copy_with_fresh_id() {
    let (_temp, mut state, service, asset_id, file) = project_with_ui_fixture();
    let before = std::fs::read_to_string(&file).unwrap();

    let (operation, new_id) =
        duplicate_ui_document_element_journaled(&service, &mut state, &asset_id, "start").unwrap();
    assert!(operation.has_effect());
    assert_eq!(new_id, "start-copy");

    let after = std::fs::read_to_string(&file).unwrap();
    // The copy sits directly after the original; removing exactly the inserted
    // block restores the file, proving everything else is byte-identical.
    let insertion = "\n      <button data-acacia-id=\"start-copy\">Start</button>";
    assert_eq!(after.replace(insertion, ""), before);
    // Both ids are present exactly once (the original id is not a prefix match).
    assert_eq!(after.matches("data-acacia-id=\"start\"").count(), 1);
    assert_eq!(after.matches("data-acacia-id=\"start-copy\"").count(), 1);

    operation.undo(&service).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    operation.redo(&service).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), after);
}

#[test]
#[cfg(feature = "editor-package-acacia-ui")]
fn rename_ui_document_element_id_journaled_touches_only_the_id_attribute() {
    let (_temp, mut state, service, asset_id, file) = project_with_ui_fixture();
    let before = std::fs::read_to_string(&file).unwrap();

    let operation = rename_ui_document_element_id_journaled(
        &service,
        &mut state,
        &asset_id,
        "panel-root",
        "hud",
    )
    .unwrap();
    assert!(operation.has_effect());

    let after = std::fs::read_to_string(&file).unwrap();
    // Only the standalone `id` attribute changes; `data-acacia-id` is untouched.
    // The leading space makes the pattern match the id attribute alone, never the
    // `data-acacia-id` that ends in the same characters.
    assert_eq!(before.replace(" id=\"panel-root\"", " id=\"hud\""), after);
    assert!(after.contains("data-acacia-id=\"panel-root\" id=\"hud\" class=\"root\""));

    operation.undo(&service).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
}

#[test]
#[cfg(feature = "editor-package-acacia-ui")]
fn rename_ui_document_element_id_journaled_removes_id_on_empty_value() {
    let (_temp, mut state, service, asset_id, file) = project_with_ui_fixture();

    let operation =
        rename_ui_document_element_id_journaled(&service, &mut state, &asset_id, "panel-root", "")
            .unwrap();
    assert!(operation.has_effect());

    let after = std::fs::read_to_string(&file).unwrap();
    assert!(after.contains("<panel data-acacia-id=\"panel-root\" class=\"root\">"));
    assert!(!after.contains(" id=\"panel-root\""));
}

#[test]
fn prepare_platform_build_params_rejects_empty_project() {
    // An empty project path means nothing is open; this must be caught on the
    // UI thread before any worker spawns, surfacing in the Build window.
    let result = prepare_platform_build_params("", "macos", "dev", false);
    assert!(matches!(result, Err(PlatformBuildError::NoOpenProject)));
}

#[test]
fn path_lookup_resolves_shell() {
    // `sh` is on PATH on every unix host the editor builds for; prove the PATH
    // walk in resolve_acacia_binary's fallback actually finds an executable.
    assert!(acacia_fs::find_executable("sh").is_some());
    assert!(acacia_fs::find_executable("definitely-not-a-real-binary-xyz").is_none());
}

#[test]
fn run_streaming_command_streams_lines_in_order() {
    // Stand-in for `acacia build`: three echoed lines must surface through the
    // reader-thread + channel path in arrival order, proving the streaming
    // seam delivers each line to `on_line` rather than buffering to the end.
    let handle = BuildCancelHandle::new();
    let mut command = Command::new("sh");
    command.arg("-c").arg("echo one; echo two; echo three");
    let mut lines = Vec::new();
    let status =
        run_streaming_command(command, &handle, |line| lines.push(line)).expect("sh should run");
    assert!(status.success());
    assert_eq!(lines, vec!["one", "two", "three"]);
}

#[test]
fn run_streaming_command_kills_live_child_on_cancel() {
    // Stand-in for a long platform build: `sleep 30` would block for 30s if not
    // killed. Trip the handle shortly after spawn; the streaming runner must
    // kill the parked child and return Cancelled well before the sleep elapses.
    let handle = BuildCancelHandle::new();
    let canceller = handle.clone();
    let killer = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(150));
        canceller.cancel();
    });

    let mut command = Command::new("sleep");
    command.arg("30");
    let start = std::time::Instant::now();
    let result = run_streaming_command(command, &handle, |_| {});
    let elapsed = start.elapsed();
    killer.join().unwrap();

    assert!(matches!(result, Err(PlatformBuildError::Cancelled)));
    assert!(
        elapsed < std::time::Duration::from_secs(5),
        "cancel did not kill the child promptly: {elapsed:?}"
    );
}

#[test]
fn run_streaming_command_does_not_wedge_when_a_grandchild_holds_the_pipe() {
    // Stand-in for `acacia run` forking the adb daemon: `sleep 5 &` is
    // backgrounded by the shell and inherits the stdout pipe, so the pipe
    // stays open for 5s after the direct child (`sh`) exits. An unconditional
    // reader join would block the worker the full 5s; the bounded wait must
    // return shortly after the child exits, well before the grandchild dies.
    let handle = BuildCancelHandle::new();
    let mut command = Command::new("sh");
    command.arg("-c").arg("sleep 5 & echo hi");
    let mut lines = Vec::new();
    let start = std::time::Instant::now();
    let status =
        run_streaming_command(command, &handle, |line| lines.push(line)).expect("sh should run");
    let elapsed = start.elapsed();
    assert!(status.success());
    assert!(lines.iter().any(|l| l == "hi"), "expected the echoed line");
    // Bounded wait is 2s; allow slack but prove we did not wait out the 5s
    // grandchild.
    assert!(
        elapsed < std::time::Duration::from_secs(4),
        "reader join wedged on the grandchild-held pipe: {elapsed:?}"
    );
}

#[cfg(unix)]
#[test]
fn cancel_kills_the_whole_process_group_not_just_the_child() {
    // `sh` backgrounds a `sleep` -- a grandchild that survives killing only
    // the direct child -- prints its pid, then waits. Because the child is
    // spawned in its own process group, cancel() must SIGKILL the whole
    // group, reaping the grandchild too. Without process-group isolation the
    // `sleep` would outlive the cancel and this test would fail.
    let handle = BuildCancelHandle::new();
    let mut command = Command::new("sh");
    command.arg("-c").arg("sleep 30 & echo $!; wait");

    let (pid_tx, pid_rx) = std::sync::mpsc::channel::<i32>();
    let canceller = handle.clone();
    let runner = std::thread::spawn(move || {
        let mut sent = false;
        let _ = run_streaming_command(command, &canceller, |line| {
            if !sent && let Ok(pid) = line.trim().parse::<i32>() {
                let _ = pid_tx.send(pid);
                sent = true;
            }
        });
    });

    let grandchild = pid_rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("grandchild pid line");
    // Alive right now (`kill -0` probes existence without signalling).
    assert_eq!(
        // SAFETY: Signal `0` delivers nothing and only checks that `grandchild` exists; the value
        // is the `$!` PID the shell printed for its background `sleep`, and `kill` takes no
        // pointers.
        unsafe { libc::kill(grandchild, 0) },
        0,
        "grandchild should be alive before cancel"
    );

    handle.cancel();
    runner.join().unwrap();

    // After the group kill the grandchild must be gone. Poll for the
    // reparent + reap (`kill -0` returns -1/ESRCH once it is reaped).
    let mut alive = true;
    for _ in 0..200 {
        // SAFETY: This is the same existence probe: signal `0` sends nothing to `grandchild` (the
        // shell's `$!` PID), so even a reused PID is only queried, and no memory crosses the call.
        if unsafe { libc::kill(grandchild, 0) } != 0 {
            alive = false;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!alive, "grandchild {grandchild} survived the group cancel");
}

#[test]
fn run_platform_build_blocking_short_circuits_when_cancelled() {
    // A handle already tripped before launch must never spawn the CLI; the
    // bogus binary path would otherwise produce a Spawn error instead.
    let handle = BuildCancelHandle::new();
    handle.cancel();
    let params = PlatformBuildParams {
        project_dir: PathBuf::from("/this/path/does/not/exist"),
        acacia_bin: PathBuf::from("/nonexistent/acacia"),
        options: PlayerBuildOptions {
            target: Some("macos".into()),
            ..Default::default()
        },
        run: false,
    };
    let result = run_platform_build_blocking(&params, &handle, |_| {});
    assert!(matches!(result, Err(PlatformBuildError::Cancelled)));
}

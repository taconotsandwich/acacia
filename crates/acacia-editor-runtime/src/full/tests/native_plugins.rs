use super::*;

fn script_fixture_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn fixture_counter(app: &App, symbol: &[u8]) -> usize {
    let registry = app
        .world
        .get_resource::<acacia_app::app::DylibRegistry>()
        .unwrap();
    let counter =
        unsafe { registry.symbol_value::<extern "C" fn() -> usize>("script_plugin", symbol) }
            .unwrap()
            .unwrap();
    counter()
}

/// A project that declares a native plugin whose dev dylib has not been built
/// must fail to enter play with a fatal, actionable error - and leave the editor
/// with no active session (never crash it). This proves the manifest resolution
/// and the editor-side surfacing of the native-play loader's hard error.
#[test]
fn enter_with_unbuilt_native_plugin_fails_actionably() {
    let project = tempfile::tempdir().unwrap();
    let plugin_dir = project.path().join("plugins/ghost");
    std::fs::create_dir_all(&plugin_dir).unwrap();
    std::fs::write(
        plugin_dir.join("Cargo.toml"),
        "[package]\nname = \"ghost\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    write_test_manifest(
        project.path(),
        &[],
        "\n[native_plugins]\nghost = { path = \"plugins/ghost\", importers = false }\n",
    );

    let mut backend = RuntimePlayBackend::new();
    let err = backend
        .enter(&falling_body_world(10.0), project.path())
        .expect_err("an unbuilt native plugin must block entering play");
    let message = err.to_string();
    assert!(
        message.contains("ghost")
            && message.contains("no compiled dylib")
            && message.contains("cargo build"),
        "the error must name the plugin and tell the user to build it: {message}"
    );
    assert!(
        !backend.is_active(),
        "a failed native-plugin load must not leave play active"
    );
}

/// A plugin crate may rename its library with `[lib].name`, and cargo then emits
/// `lib<library name>` rather than `lib<package name>`. Play mode must look for
/// that artifact, or such a plugin can never enter play at all. The user-facing
/// half of the message still names the package.
#[test]
fn native_plugin_dylib_path_uses_library_name() {
    let project = tempfile::tempdir().unwrap();
    let plugin_dir = project.path().join("plugins/ghost");
    std::fs::create_dir_all(&plugin_dir).unwrap();
    std::fs::write(
        plugin_dir.join("Cargo.toml"),
        "[package]\nname = \"ghost\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\nname = \"phantom\"\ncrate-type = [\"cdylib\"]\n",
    )
    .unwrap();
    write_test_manifest(
        project.path(),
        &[],
        "\n[native_plugins]\nghost = { path = \"plugins/ghost\", importers = false }\n",
    );

    let mut backend = RuntimePlayBackend::new();
    let err = backend
        .enter(&falling_body_world(10.0), project.path())
        .expect_err("an unbuilt native plugin must block entering play");
    let message = err.to_string();
    assert!(
        message.contains(&acacia_dylib::dylib_filename("phantom")),
        "the resolved dylib path must use the crate's [lib] name: {message}"
    );
    assert!(
        !message.contains(&acacia_dylib::dylib_filename("ghost")),
        "the resolved dylib path must not be derived from the package name: {message}"
    );
    assert!(
        message.contains("native plugin 'ghost'"),
        "the error must still name the plugin package for the user: {message}"
    );
}

/// A project that declares a built native plugin loads it into the live play
/// session (the plain fixture is script-less, so it stays in the registry), logs
/// the load, and - after Stop - loads it again on replay into the fresh session.
#[test]
fn enter_loads_built_native_plugin_and_replays() {
    let fixture_dir = build_dylib_fixture("test-plugin");
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(
        project.path(),
        &[],
        &format!(
            "\n[native_plugins]\ndemo = {{ path = {:?}, importers = false }}\n",
            fixture_dir.to_str().unwrap()
        ),
    );

    let mut backend = RuntimePlayBackend::new();
    let result = backend
        .enter(&falling_body_world(10.0), project.path())
        .expect("a project with a built native plugin should enter play");
    assert!(backend.is_active());
    assert!(
        result
            .logs
            .iter()
            .any(|log| log.message.contains("native plugin 'test-plugin'")),
        "entering play must log the loaded native plugin, got {:?}",
        result.logs
    );
    {
        let session = backend.session.as_ref().unwrap();
        assert!(
            session
                .app
                .world
                .get_resource::<acacia_app::app::DylibRegistry>()
                .expect("a native-plugin play session has a dylib registry")
                .is_loaded("test_plugin"),
            "the built native plugin must be loaded into the live play session"
        );
    }

    // Stop, then replay: a second session loads the plugin again into its fresh
    // world (the per-session App and its registry are rebuilt from scratch).
    backend.exit().unwrap();
    assert!(!backend.is_active());
    backend
        .enter(&falling_body_world(10.0), project.path())
        .expect("replaying should load the native plugin again");
    let session = backend.session.as_ref().unwrap();
    assert!(
        session
            .app
            .world
            .get_resource::<acacia_app::app::DylibRegistry>()
            .expect("registry present on replay")
            .is_loaded("test_plugin"),
        "replay must reload the native plugin into the fresh session"
    );
}

#[test]
fn rust_script_plugin_attaches_and_ticks_in_editor_play() {
    let _guard = script_fixture_lock();
    let fixture_dir = build_dylib_fixture("script-plugin");
    let dylib = acacia_dylib::dylib_output_path(&fixture_dir, "script-plugin", "debug");
    let mut probe = App::new();
    probe.load_dylib_plugin(&dylib).unwrap();
    let registry = probe
        .world
        .get_resource::<acacia_app::app::DylibRegistry>()
        .unwrap();
    let reset = unsafe {
        registry.symbol_value::<extern "C" fn()>("script_plugin", b"script_plugin_reset\0")
    }
    .unwrap()
    .unwrap();
    reset();

    let project = tempfile::tempdir().unwrap();
    write_test_manifest(
        project.path(),
        &[],
        &format!(
            "\n[native_plugins]\nscript = {{ path = {:?}, importers = false }}\n",
            fixture_dir.to_str().unwrap()
        ),
    );
    let mut world = authored_script_world();
    world.nodes[0].scripts.clear();
    world.nodes[0].scripts.insert(
        "script_plugin::Ticker".to_owned(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );

    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, project.path()).unwrap();
    backend.step(1).unwrap();
    assert_eq!(fixture_counter(&probe, b"script_plugin_update_count\0"), 1);
    let manifest = std::fs::read_to_string(
        project
            .path()
            .join("build/editor/debug/scripts-native/native_behavior_manifest.json"),
    )
    .unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    let behavior = &manifest["behaviors"][0];
    assert_eq!(behavior["fullName"], "script_plugin::Ticker");
    let fields = behavior["fields"].as_array().unwrap();
    assert_eq!(
        fields
            .iter()
            .map(|field| field["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["speed", "label", "target", "texture"]
    );
    assert_eq!(fields[0]["ty"]["kind"], "u32");
    assert_eq!(fields[1]["ty"]["kind"], "string");
    assert_eq!(fields[2]["ty"]["kind"], "entityRef");
    assert_eq!(fields[3]["ty"]["kind"], "assetRef");
    // The plugin's own `Default` reaches the editor: a reference field's unset
    // spelling is the empty string, not a nil UUID or a missing key.
    assert_eq!(fields[0]["defaultValue"], serde_json::json!(0));
    assert_eq!(fields[1]["defaultValue"], serde_json::json!(""));
    assert_eq!(fields[2]["defaultValue"], serde_json::json!(""));
    assert_eq!(fields[3]["defaultValue"], serde_json::json!(""));

    // The second fixture script carries list fields. Their element kind travels
    // across the ABI on its own, so the manifest has to rebuild the array
    // wrapper - and a list default has to survive as a real array, including a
    // non-empty one.
    let listy = &manifest["behaviors"][1];
    assert_eq!(listy["fullName"], "script_plugin::Trail");
    let list_fields = listy["fields"].as_array().unwrap();
    assert_eq!(
        list_fields
            .iter()
            .map(|field| field["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["weights", "tags", "targets"]
    );
    assert_eq!(list_fields[0]["ty"]["kind"], "array");
    assert_eq!(list_fields[0]["ty"]["element"]["kind"], "f32");
    assert_eq!(list_fields[1]["ty"]["kind"], "array");
    assert_eq!(list_fields[1]["ty"]["element"]["kind"], "string");
    assert_eq!(list_fields[2]["ty"]["kind"], "array");
    assert_eq!(list_fields[2]["ty"]["element"]["kind"], "entityRef");
    assert_eq!(list_fields[0]["defaultValue"], serde_json::json!([]));
    assert_eq!(
        list_fields[1]["defaultValue"],
        serde_json::json!(["unauthored"])
    );
    assert_eq!(list_fields[2]["defaultValue"], serde_json::json!([]));
    backend.exit().unwrap();
}

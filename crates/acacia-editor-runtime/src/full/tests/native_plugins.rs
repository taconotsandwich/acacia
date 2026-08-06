use super::*;

fn script_fixture_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Where the editor reads a project's Rust behaviours from.
fn native_manifest_path(project: &Path) -> std::path::PathBuf {
    project.join("build/editor/debug/scripts-native/native_behavior_manifest.json")
}

fn read_native_manifest(project: &Path) -> serde_json::Value {
    let text = std::fs::read_to_string(native_manifest_path(project))
        .expect("the native behavior manifest should exist");
    serde_json::from_str(&text).expect("the native behavior manifest should be JSON")
}

fn write_stale_manifest(project: &Path, contents: &str) -> std::path::PathBuf {
    let path = native_manifest_path(project);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, contents).unwrap();
    path
}

/// Everything the `script-plugin` fixture must put in the manifest, whichever
/// path wrote it.
fn assert_script_plugin_manifest(manifest: &serde_json::Value) {
    // The writer sorts by full name, so this is also the fixture's script set.
    assert_eq!(
        manifest["behaviors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|behavior| behavior["fullName"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "script_plugin::InputCounter",
            "script_plugin::Ticker",
            "script_plugin::Trail",
        ]
    );

    // The input-reading script carries no authored fields at all: a script whose
    // whole state comes from an engine resource still reaches the editor.
    assert_eq!(
        manifest["behaviors"][0]["fields"].as_array().unwrap(),
        &Vec::<serde_json::Value>::new()
    );

    let behavior = &manifest["behaviors"][1];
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

    // One fixture script carries list fields. Their element kind travels across
    // the ABI on its own, so the manifest has to rebuild the array wrapper - and
    // a list default has to survive as a real array, including a non-empty one.
    let listy = &manifest["behaviors"][2];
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
}

/// Copy a built fixture plugin into `project` as a crate-shaped directory of its
/// own.
///
/// A script-bearing dylib is retained for the life of the process once it is
/// loaded, and the shared fixture staging directory is rewritten by every fixture
/// build - overwriting a file that is still mapped corrupts the running image. A
/// private copy is the seam that keeps the two apart.
fn stage_private_plugin_copy(fixture_dir: &Path, project: &Path, name: &str) -> std::path::PathBuf {
    let crate_dir = project.join("plugins").join(name);
    let dylib = acacia_dylib::dylib_output_path(&crate_dir, name, "debug");
    std::fs::create_dir_all(dylib.parent().expect("a staged dylib has a parent")).unwrap();
    std::fs::copy(fixture_dir.join("Cargo.toml"), crate_dir.join("Cargo.toml"))
        .expect("copy the fixture manifest");
    std::fs::copy(
        acacia_dylib::dylib_output_path(fixture_dir, name, "debug"),
        &dylib,
    )
    .expect("copy the fixture dylib");
    crate_dir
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
    assert_script_plugin_manifest(&read_native_manifest(project.path()));
    backend.exit().unwrap();
}

/// A project with no native plugins must end up with no native manifest: a
/// leftover from plugins that have since been dropped would keep offering scripts
/// nothing can attach.
#[test]
fn refreshing_without_native_plugins_removes_a_stale_manifest() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &[], "");
    let manifest_path = write_stale_manifest(
        project.path(),
        r#"{"schemaVersion":1,"behaviors":[{"fullName":"gone::Ghost","name":"Ghost","typeId":1,"callbackMask":0,"dimension":"general"}]}"#,
    );

    let outcome = refresh_native_script_manifest(project.path()).unwrap();

    assert_eq!(outcome, NativeScriptManifestRefresh::NoPlugins);
    assert!(
        !manifest_path.exists(),
        "a project without native plugins must not keep a native manifest"
    );
}

/// A declared but unbuilt plugin is an ordinary state, not a fault: report it and
/// leave whatever the project already had alone. Nothing is compiled here, so an
/// unbuilt plugin cannot be read.
#[test]
fn refreshing_an_unbuilt_plugin_keeps_the_manifest_on_disk() {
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
    let previous = r#"{"schemaVersion":1,"behaviors":[]}"#;
    let manifest_path = write_stale_manifest(project.path(), previous);

    let outcome = refresh_native_script_manifest(project.path()).unwrap();

    assert_eq!(
        outcome,
        NativeScriptManifestRefresh::NotBuilt {
            plugin: "ghost".to_string()
        }
    );
    assert_eq!(std::fs::read_to_string(&manifest_path).unwrap(), previous);
}

/// A project whose manifest cannot be resolved at all is a hard failure the host
/// surfaces; the manifest on disk is still left untouched.
#[test]
fn refreshing_reports_an_unresolvable_project() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(
        project.path(),
        &[],
        "\n[native_plugins]\nghost = { path = \"plugins/missing\", importers = false }\n",
    );
    let previous = r#"{"schemaVersion":1,"behaviors":[]}"#;
    let manifest_path = write_stale_manifest(project.path(), previous);

    let error = refresh_native_script_manifest(project.path())
        .expect_err("an unresolvable native plugin must fail the refresh");

    assert!(
        error.contains("ghost") || error.contains("missing"),
        "the error must point at the offending plugin: {error}"
    );
    assert_eq!(std::fs::read_to_string(&manifest_path).unwrap(), previous);
}

/// The refresh is what puts a project's Rust scripts in the editor's attach list
/// before any play session: it loads the built dylibs and writes the same
/// manifest, at the same path, that entering play writes.
#[test]
fn refreshing_writes_the_manifest_from_a_built_plugin() {
    let _guard = script_fixture_lock();
    let fixture_dir = build_dylib_fixture("script-plugin");
    let project = tempfile::tempdir().unwrap();
    let plugin_dir = stage_private_plugin_copy(&fixture_dir, project.path(), "script-plugin");
    write_test_manifest(
        project.path(),
        &[],
        &format!(
            "\n[native_plugins]\nscript = {{ path = {:?}, importers = false }}\n",
            plugin_dir.to_str().unwrap()
        ),
    );

    let outcome = refresh_native_script_manifest(project.path()).unwrap();

    assert_eq!(outcome, NativeScriptManifestRefresh::Written { plugins: 1 });
    let manifest = read_native_manifest(project.path());
    assert_eq!(manifest["schemaVersion"], 1);
    assert_script_plugin_manifest(&manifest);
}

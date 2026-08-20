use super::*;

fn script_fixture_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Where the editor reads a project's Rust behaviours from.
fn native_manifest_path(project: &Path) -> std::path::PathBuf {
    project.join("build/editor/debug/scripts-native/native_behavior_manifest.json")
}

fn native_data_manifest_path(project: &Path) -> std::path::PathBuf {
    project.join("build/editor/debug/scripts-native/native_data_manifest.json")
}

fn read_native_manifest(project: &Path) -> serde_json::Value {
    let text = std::fs::read_to_string(native_manifest_path(project))
        .expect("the native behavior manifest should exist");
    serde_json::from_str(&text).expect("the native behavior manifest should be JSON")
}

fn read_native_data_manifest(project: &Path) -> serde_json::Value {
    let text = std::fs::read_to_string(native_data_manifest_path(project))
        .expect("the native data manifest should exist");
    serde_json::from_str(&text).expect("the native data manifest should be JSON")
}

fn write_stale_manifest(project: &Path, contents: &str) -> std::path::PathBuf {
    let path = native_manifest_path(project);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, contents).unwrap();
    path
}

fn write_stale_data_manifest(project: &Path, contents: &str) -> std::path::PathBuf {
    let path = native_data_manifest_path(project);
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
    assert_eq!(fields[3]["ty"]["asset_type"]["key"], "acacia.image.texture");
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

fn assert_script_plugin_data_manifest(manifest: &serde_json::Value) {
    assert_eq!(manifest["schemaVersion"], 1);
    let types = manifest["types"].as_array().unwrap();
    assert_eq!(types.len(), 1);

    let data_type = &types[0];
    assert_eq!(data_type["fullName"], "script_plugin::WeaponStatsV2");
    assert_eq!(data_type["name"], "WeaponStatsV2");
    assert_eq!(data_type["catalogId"], "script_plugin.weaponstatsv2");
    assert_eq!(
        data_type["typeId"],
        acacia_script_rs::ScriptTypeId::from_name("script_plugin::WeaponStatsV2").0
    );

    let fields = data_type["fields"].as_array().unwrap();
    assert_eq!(
        fields
            .iter()
            .map(|field| field["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["damage", "title", "critical", "levels"]
    );
    assert_eq!(fields[0]["ty"]["kind"], "f32");
    assert_eq!(fields[1]["ty"]["kind"], "string");
    assert_eq!(fields[2]["ty"]["kind"], "bool");
    assert_eq!(fields[3]["ty"]["kind"], "array");
    assert_eq!(fields[3]["ty"]["element"]["kind"], "u32");
    assert_eq!(fields[0]["defaultValue"], serde_json::json!(12.5));
    assert_eq!(fields[1]["defaultValue"], serde_json::json!("starter"));
    assert_eq!(fields[2]["defaultValue"], serde_json::json!(true));
    assert_eq!(fields[3]["defaultValue"], serde_json::json!([2, 5]));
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
    assert_script_plugin_data_manifest(&read_native_data_manifest(project.path()));
    backend.exit().unwrap();
}

/// A project with no native plugins must end up with no native manifests:
/// leftovers would keep offering scripts and data schemas nothing can load.
#[test]
fn refreshing_without_native_plugins_removes_stale_manifests() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &[], "");
    let behavior_manifest_path = write_stale_manifest(
        project.path(),
        r#"{"schemaVersion":1,"behaviors":[{"fullName":"gone::Ghost","name":"Ghost","typeId":1,"callbackMask":0,"dimension":"general"}]}"#,
    );
    let data_manifest_path = write_stale_data_manifest(
        project.path(),
        r#"{"schemaVersion":1,"types":[{"fullName":"gone::GhostData","name":"GhostData","typeId":2,"catalogId":"gone.ghostdata","fields":[]}]}"#,
    );

    let outcome = refresh_native_script_manifest(project.path()).unwrap();

    assert_eq!(outcome, NativeScriptManifestRefresh::NoPlugins);
    assert!(
        !behavior_manifest_path.exists(),
        "a project without native plugins must not keep a native behavior manifest"
    );
    assert!(
        !data_manifest_path.exists(),
        "a project without native plugins must not keep a native data manifest"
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
    assert_script_plugin_data_manifest(&read_native_data_manifest(project.path()));
}

#[test]
fn data_only_plugin_manifest_writes_typed_scalar_and_list_asset_refs() {
    const DATA_NAME: &str = "data_only::WeaponStatsV2";
    const DAMAGE_FIELD: &str = "damage";
    const ICON_FIELD: &str = "icon";
    const TEXTURES_FIELD: &str = "textures";
    const ASSET_TYPE: &str = "acacia.image.texture";

    unsafe extern "C" fn construct(dst: *mut core::ffi::c_void) {
        dst.cast::<u32>().write(7);
    }

    unsafe extern "C" fn drop_in_place(_: *mut core::ffi::c_void) {}

    unsafe extern "C" fn deserialize(
        _: *mut core::ffi::c_void,
        _: *const u8,
        _: usize,
    ) -> acacia_script_rs::DeserializeStatus {
        acacia_script_rs::DeserializeStatus::OK
    }

    let fields = [
        acacia_script_rs::FieldMeta {
            name_ptr: DAMAGE_FIELD.as_ptr(),
            name_len: DAMAGE_FIELD.len(),
            asset_type_ptr: std::ptr::null(),
            asset_type_len: 0,
            kind: acacia_script_rs::FieldKind::U32 as u32,
            flags: 0,
        },
        acacia_script_rs::FieldMeta {
            name_ptr: ICON_FIELD.as_ptr(),
            name_len: ICON_FIELD.len(),
            asset_type_ptr: ASSET_TYPE.as_ptr(),
            asset_type_len: ASSET_TYPE.len(),
            kind: acacia_script_rs::FieldKind::AssetRef as u32,
            flags: 0,
        },
        acacia_script_rs::FieldMeta {
            name_ptr: TEXTURES_FIELD.as_ptr(),
            name_len: TEXTURES_FIELD.len(),
            asset_type_ptr: ASSET_TYPE.as_ptr(),
            asset_type_len: ASSET_TYPE.len(),
            kind: acacia_script_rs::FieldKind::AssetRef as u32,
            flags: acacia_script_rs::FIELD_FLAG_LIST,
        },
    ];
    let defaults = acacia_scripting_core::encode_fields(&[(
        DAMAGE_FIELD.to_owned(),
        acacia_scripting_core::AuthoredValue::Integer(7),
    )]);
    let records = [acacia_script_rs::DataRecord {
        name_ptr: DATA_NAME.as_ptr(),
        name_len: DATA_NAME.len(),
        size: std::mem::size_of::<u32>(),
        align: std::mem::align_of::<u32>(),
        construct,
        drop_in_place,
        deserialize,
        fields: fields.as_ptr(),
        field_count: fields.len(),
        field_defaults: defaults.as_ptr(),
        field_defaults_len: defaults.len(),
    }];
    let manifest = acacia_script_rs::ScriptManifest {
        abi_revision: acacia_script_rs::SCRIPT_ABI_REVISION,
        record_count: 0,
        records: std::ptr::null(),
        data_record_count: records.len(),
        data_records: records.as_ptr(),
    };
    let mut data = acacia_script_rs::NativeDataRegistry::new();
    // SAFETY: every record span remains live for registration and the thunks
    // describe u32 storage exactly.
    unsafe { data.register_manifest(&manifest) }.unwrap();

    let project = tempfile::tempdir().unwrap();
    let scripts_dir = project.path().join("build/editor/debug/scripts-native");
    native_play::write_registries(None, Some(&data), &scripts_dir).unwrap();

    let written = read_native_data_manifest(project.path());
    assert_eq!(written["schemaVersion"], 1);
    assert_eq!(written["types"][0]["fullName"], DATA_NAME);
    assert_eq!(written["types"][0]["name"], "WeaponStatsV2");
    assert_eq!(
        written["types"][0]["typeId"],
        acacia_script_rs::ScriptTypeId::from_name(DATA_NAME).0
    );
    assert_eq!(written["types"][0]["catalogId"], "data_only.weaponstatsv2");
    assert_eq!(written["types"][0]["fields"][0]["ty"]["kind"], "u32");
    assert_eq!(written["types"][0]["fields"][0]["defaultValue"], 7);
    let icon_type = &written["types"][0]["fields"][1]["ty"];
    assert_eq!(icon_type["kind"], "assetRef");
    assert_eq!(icon_type["asset_type"]["key"], ASSET_TYPE);
    let textures_type = &written["types"][0]["fields"][2]["ty"];
    assert_eq!(textures_type["kind"], "array");
    assert_eq!(textures_type["element"]["kind"], "assetRef");
    assert_eq!(textures_type["element"]["asset_type"]["key"], ASSET_TYPE);
    assert!(
        !native_manifest_path(project.path()).exists(),
        "a data-only registry must not publish a behavior manifest"
    );
}

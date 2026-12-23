use super::*;
use acacia_editor_manifest::{NativeScriptManifestRefresh, refresh_native_script_manifest};

/// Where the editor reads a project's Rust behaviours from.
fn native_manifest_path(project: &Path) -> std::path::PathBuf {
    project.join("builds/editor/debug/scripts-native/native_behavior_manifest.json")
}

fn native_data_manifest_path(project: &Path) -> std::path::PathBuf {
    project.join("builds/editor/debug/scripts-native/native_data_manifest.json")
}

fn read_native_manifest(project: &Path) -> serde_json::Value {
    let text =
        std::fs::read_to_string(native_manifest_path(project)).expect("the native behavior manifest should exist");
    serde_json::from_str(&text).expect("the native behavior manifest should be JSON")
}

fn read_native_data_manifest(project: &Path) -> serde_json::Value {
    let text =
        std::fs::read_to_string(native_data_manifest_path(project)).expect("the native data manifest should exist");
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
    // whole state comes from an engine resource still reaches the editor. Its
    // descriptor omits the empty field list, as every descriptor does.
    assert!(manifest["behaviors"][0]["descriptor"].is_object());
    assert!(manifest["behaviors"][0]["descriptor"].get("fields").is_none());

    let behavior = &manifest["behaviors"][1];
    let fields = behavior["descriptor"]["fields"].as_array().unwrap();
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
    let list_fields = listy["descriptor"]["fields"].as_array().unwrap();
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
    assert_eq!(list_fields[1]["defaultValue"], serde_json::json!(["unauthored"]));
    assert_eq!(list_fields[2]["defaultValue"], serde_json::json!([]));
}

fn assert_script_plugin_data_manifest(manifest: &serde_json::Value) {
    let types = manifest["types"].as_array().unwrap();
    assert_eq!(types.len(), 1);

    let data_type = &types[0];
    assert_eq!(data_type["fullName"], "script_plugin::WeaponStatsV2");
    assert_eq!(data_type["name"], "script_plugin::WeaponStatsV2");
    assert_eq!(
        data_type["typeId"],
        acacia_scripting_core::ScriptTypeId::from_name("script_plugin::WeaponStatsV2").value()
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

fn published_document(project: &Path, crate_dir: &Path) -> std::path::PathBuf {
    use acacia_project::native_plugins::play_image::{ProjectPlayImage, image_root};
    let project = project.canonicalize().unwrap();
    let root = image_root(&project);
    let image_dir = root.join("images/fixture");
    std::fs::create_dir_all(&image_dir).unwrap();
    let executable = image_dir.join("play-fixture");
    std::fs::write(&executable, "metadata-only fixture").unwrap();
    let manifest = image_dir.join("scripts.json");
    let editor_declarations = image_dir.join("editor-declarations.json");
    std::fs::write(&editor_declarations, "{}").unwrap();
    let image = ProjectPlayImage {
        engine_source: acacia_project::native_plugins::EngineSource {
            root: Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .canonicalize()
                .unwrap(),
            identity: acacia_engine_identity::compiled(),
        },
        executable,
        editor_declarations,
        manifest: manifest.clone(),
        project_root: project,
        script_crates: vec![crate_dir.canonicalize().unwrap()],
    };
    let project_manifest = acacia_project::manifest::ProjectManifest::default();
    let mut receipt = serde_json::to_value(&image).unwrap();
    receipt["input_fingerprint"] =
        serde_json::to_value(ProjectPlayImage::fingerprint(&project_manifest).unwrap()).unwrap();
    std::fs::write(root.join("current.json"), serde_json::to_vec(&receipt).unwrap()).unwrap();
    manifest
}

/// Stage the fixture plugin as a crate of its own inside `project`, carrying the
/// script manifest its own image published.
///
/// Cargo resolves the fixture's own source and dependencies. The script
/// metadata comes from its publishing image.
fn stage_published_plugin(project: &Path, name: &str) -> std::path::PathBuf {
    let publisher = build_fixture_binary("acacia-dylib", name, "script-plugin-emit");
    acacia_project::cargo_workspace::write_default(project, &[&format!("plugins/{name}")]).unwrap();
    let crate_dir = project.join("plugins").join(name);
    stage_fixture_manifest("acacia-dylib", name, &crate_dir);
    let document = published_document(project, &crate_dir);
    let output = std::process::Command::new(&publisher)
        .arg(&document)
        .output()
        .unwrap_or_else(|error| panic!("running {}: {error}", publisher.display()));
    assert!(
        output.status.success(),
        "{} exited with {}:\n{}",
        publisher.display(),
        output.status,
        String::from_utf8_lossy(&output.stderr),
    );
    crate_dir
}

/// A project that declares a native plugin whose dev dylib has not been built
/// must fail to enter play with a fatal, actionable error - and leave the editor
/// with no active session (never crash it). This proves the manifest resolution
/// and the editor-side surfacing of the native-play loader's hard error.
#[cfg(feature = "native-play")]
#[test]
fn enter_with_unbuilt_native_plugin_fails_actionably() {
    let project = tempfile::tempdir().unwrap();
    acacia_project::cargo_workspace::write_default(project.path(), &["plugins/ghost"]).unwrap();
    let plugin_dir = project.path().join("plugins/ghost");
    std::fs::create_dir_all(plugin_dir.join("src")).unwrap();
    std::fs::write(plugin_dir.join("src/lib.rs"), "").unwrap();
    std::fs::write(
        plugin_dir.join("Cargo.toml"),
        "[package]\nname = \"ghost\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[lib]\ncrate-type = [\"cdylib\"]\n",
    )
    .unwrap();
    write_test_manifest(
        project.path(),
        &[],
        "\n[native_plugins]\nghost = { path = \"plugins/ghost\", importers = false }\n",
    );

    let mut backend = RuntimePlayBackend::new(&[]);
    let err = backend
        .enter(PlaySessionStart::new(&node_world_at(10.0), project.path()))
        .expect_err("an unbuilt native plugin must block entering play");
    assert!(
        matches!(
            &err,
            PlayError::NativePluginNotBuilt { plugin, crate_dir, .. }
                if plugin == "ghost" && crate_dir.ends_with("plugins/ghost")
        ),
        "the error must name the unbuilt plugin and its crate directory: {err}"
    );
    assert!(
        !backend.is_active(),
        "a failed native-plugin load must not leave play active"
    );
}

/// A build without `native-play` carries no plugin loader, so a project that
/// declares native plugins is refused by name instead of played without them: a
/// session that silently dropped the project's scripts looks exactly like a
/// project whose scripts do nothing.
#[cfg(not(feature = "native-play"))]
#[test]
fn enter_without_native_play_refuses_a_project_that_declares_plugins() {
    let project = tempfile::tempdir().unwrap();
    acacia_project::cargo_workspace::write_default(project.path(), &["plugins/ghost"]).unwrap();
    let plugin_dir = project.path().join("plugins/ghost");
    std::fs::create_dir_all(plugin_dir.join("src")).unwrap();
    std::fs::write(plugin_dir.join("src/lib.rs"), "").unwrap();
    std::fs::write(
        plugin_dir.join("Cargo.toml"),
        "[package]\nname = \"ghost\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[lib]\ncrate-type = [\"cdylib\"]\n",
    )
    .unwrap();
    write_test_manifest(
        project.path(),
        &[],
        "\n[native_plugins]\nghost = { path = \"plugins/ghost\", importers = false }\n",
    );

    let mut backend = RuntimePlayBackend::new(&[]);
    let err = backend
        .enter(PlaySessionStart::new(&node_world_at(10.0), project.path()))
        .expect_err("a build without native-play must refuse a project with native plugins");
    let message = err.to_string();
    assert!(
        message.contains("built without native-play") && message.contains("ghost"),
        "the refusal must say why it refused and name the plugin: {message}"
    );
    assert!(
        !backend.is_active(),
        "a refused native-plugin load must not leave play active"
    );
}

/// A plugin crate may rename its library with `[lib].name`, and cargo then emits
/// `lib<library name>` rather than `lib<package name>`. Play mode must look for
/// that artifact, or such a plugin can never enter play at all. The user-facing
/// half of the message still names the package.
#[cfg(feature = "native-play")]
#[test]
fn native_plugin_dylib_path_uses_library_name() {
    let project = tempfile::tempdir().unwrap();
    acacia_project::cargo_workspace::write_default(project.path(), &["plugins/ghost"]).unwrap();
    let plugin_dir = project.path().join("plugins/ghost");
    std::fs::create_dir_all(plugin_dir.join("src")).unwrap();
    std::fs::write(plugin_dir.join("src/lib.rs"), "").unwrap();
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

    let mut backend = RuntimePlayBackend::new(&[]);
    let err = backend
        .enter(PlaySessionStart::new(&node_world_at(10.0), project.path()))
        .expect_err("an unbuilt native plugin must block entering play");
    let expected_dylib = acacia_dylib::dylib_filename("phantom");
    assert!(
        matches!(
            &err,
            PlayError::NativePluginNotBuilt { plugin, dylib, .. }
                if plugin == "ghost" && dylib.file_name() == Some(std::ffi::OsStr::new(&expected_dylib))
        ),
        "the error must name package 'ghost' and the [lib] dylib '{expected_dylib}': {err}"
    );
}

/// A project that declares a built native plugin loads it into the live play
/// session (the fixture is script-less, so it stays in the registry), logs the
/// load, and - after Stop - loads it again on replay into the fresh session.
/// The fixture is a game's importer plugin: it names only the `acacia` facade
/// and declares its importer with `#[asset_importer]`, so the project declares
/// it as the importer plugin it is.
#[cfg(feature = "native-play")]
#[test]
fn enter_loads_built_native_plugin_and_replays() {
    const PACKAGE: &str = "native-importer-workflow";
    // `#[asset_importer]` exports the plugin under its crate's name.
    const PLUGIN: &str = "native_importer_workflow";

    let project = tempfile::tempdir().unwrap();
    let (fixture_dir, built_dylib) = build_dylib_fixture(project.path(), "acacia-import", PACKAGE);
    write_test_manifest(
        project.path(),
        &[],
        &format!(
            "\n[native_plugins]\ndemo = {{ path = {:?}, importers = true }}\n",
            fixture_dir.to_str().unwrap()
        ),
    );
    stage_fixture_dylib(project.path(), &built_dylib);

    let mut backend = RuntimePlayBackend::new(&[]);
    let result = backend
        .enter(PlaySessionStart::new(&node_world_at(10.0), project.path()))
        .expect("a project with a built native plugin should enter play");
    assert!(backend.is_active());
    assert!(
        result
            .logs
            .iter()
            .any(|log| log.message.contains(&format!("native plugin '{PACKAGE}'"))),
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
                .is_loaded(PLUGIN),
            "the built native plugin must be loaded into the live play session"
        );
    }

    // Stop, then replay: a second session loads the plugin again into its fresh
    // world (the per-session App and its registry are rebuilt from scratch).
    backend.exit().unwrap();
    assert!(!backend.is_active());
    backend
        .enter(PlaySessionStart::new(&node_world_at(10.0), project.path()))
        .expect("replaying should load the native plugin again");
    let session = backend.session.as_ref().unwrap();
    assert!(
        session
            .app
            .world
            .get_resource::<acacia_app::app::DylibRegistry>()
            .expect("registry present on replay")
            .is_loaded(PLUGIN),
        "replay must reload the native plugin into the fresh session"
    );
}

/// A project with no native plugins must end up with no native manifests:
/// leftovers would keep offering scripts and data schemas nothing can load.
#[test]
fn refreshing_without_native_plugins_removes_stale_manifests() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &[], "");
    let behavior_manifest_path = write_stale_manifest(project.path(), "stale behavior metadata");
    let data_manifest_path = write_stale_data_manifest(project.path(), "stale data metadata");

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
    write_unbuilt_script_plugin(project.path());
    write_test_manifest(
        project.path(),
        &[],
        "\n[native_plugins]\nghost = { path = \"plugins/ghost\", importers = false }\n",
    );
    let previous = "previously published behavior metadata";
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
    let previous = "previously published behavior metadata";
    let manifest_path = write_stale_manifest(project.path(), previous);
    // Only a project with a published image resolves its plugins; an unbuilt
    // one stops at NotBuilt before it looks for them.
    published_document(project.path(), project.path());

    let error = refresh_native_script_manifest(project.path())
        .expect_err("an unresolvable native plugin must fail the refresh");

    assert!(
        matches!(
            &error,
            acacia_editor_manifest::NativeRefreshError::ResolvePlugins(source)
                if matches!(
                    source.as_ref(),
                    acacia_project::native_plugins::NativePluginError::ResolvePluginDirectory { plugin, path, .. }
                        if plugin == "ghost" && path.ends_with("plugins/missing")
                )
        ),
        "the error must point at the offending plugin: {error}"
    );
    assert_eq!(std::fs::read_to_string(&manifest_path).unwrap(), previous);
}

/// The refresh is what puts a project's Rust scripts in the editor's attach list
/// before any play session: it reads the script manifest each plugin published
/// and writes the same manifest, at the same path, that entering play writes -
/// with the plugin's own code nowhere near this process.
#[test]
fn refreshing_writes_the_manifest_from_a_built_plugin() {
    let project = tempfile::tempdir().unwrap();
    let plugin_dir = stage_published_plugin(project.path(), "script-plugin");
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
    assert_script_plugin_manifest(&manifest);
    assert_script_plugin_data_manifest(&read_native_data_manifest(project.path()));
}

/// A document written to a schema this editor does not read, and a document that
/// is not one at all, are both hard failures that name the plugin - and neither
/// may disturb the manifest the editor already had. Silently keeping a stale
/// reading, or wiping the attach list because one file went bad, are the two
/// ways this could mislead someone.
#[test]
fn refreshing_reports_an_unreadable_script_manifest() {
    let project = tempfile::tempdir().unwrap();
    let plugin_dir = write_unbuilt_script_plugin(project.path());
    write_test_manifest(
        project.path(),
        &[],
        "\n[native_plugins]\nghost = { path = \"plugins/ghost\", importers = false }\n",
    );
    let previous = "previously published behavior metadata";
    let manifest_path = write_stale_manifest(project.path(), previous);
    let document = published_document(project.path(), &plugin_dir);
    std::fs::create_dir_all(document.parent().unwrap()).unwrap();

    let stale = serde_json::json!({
        "schema": acacia_script_manifest::SCRIPT_MANIFEST_JSON_SCHEMA + 1,
        "abi_revision": acacia_script_manifest::SCRIPT_ABI_REVISION,
        "scripts": [],
        "data": [],
        "zone_schemas": [],
    })
    .to_string();
    for (case, contents) in [("stale", stale.as_str()), ("malformed", "{ not a manifest")] {
        std::fs::write(&document, contents).unwrap();

        let error = refresh_native_script_manifest(project.path())
            .expect_err("a stale or malformed script manifest must fail the refresh");

        assert!(
            matches!(
                error,
                acacia_editor_manifest::NativeRefreshError::ParseScriptManifest { .. }
            ),
            "the {case} document's error must identify invalid script metadata: {error}"
        );
        assert_eq!(std::fs::read_to_string(&manifest_path).unwrap(), previous);
    }
}

#[cfg(feature = "native-play")]
#[test]
fn data_only_plugin_manifest_writes_typed_scalar_and_list_asset_refs() {
    const DATA_NAME: &str = "data_only::WeaponStatsV2";
    const DAMAGE_FIELD: &str = "damage";
    const ICON_FIELD: &str = "icon";
    const TEXTURES_FIELD: &str = "textures";
    const ASSET_TYPE: &str = "acacia.image.texture";

    static FIELDS: [acacia_script_host::registry::records::FieldMeta; 3] = [
        acacia_script_host::registry::records::FieldMeta {
            replication: acacia_script_fields::ReplicationPolicy::NONE,
            name: DAMAGE_FIELD,
            asset_type: None,
            kind: acacia_script_manifest::FieldKind::U32,
            container: acacia_script_manifest::FieldContainer::Single,
            attributes: &[],
            former_names: &[],
            children: &[],
            variants: &[],
        },
        acacia_script_host::registry::records::FieldMeta {
            replication: acacia_script_fields::ReplicationPolicy::NONE,
            name: ICON_FIELD,
            asset_type: Some(ASSET_TYPE),
            kind: acacia_script_manifest::FieldKind::AssetRef,
            container: acacia_script_manifest::FieldContainer::Single,
            attributes: &[],
            former_names: &[],
            children: &[],
            variants: &[],
        },
        acacia_script_host::registry::records::FieldMeta {
            replication: acacia_script_fields::ReplicationPolicy::NONE,
            name: TEXTURES_FIELD,
            asset_type: Some(ASSET_TYPE),
            kind: acacia_script_manifest::FieldKind::AssetRef,
            container: acacia_script_manifest::FieldContainer::List,
            attributes: &[],
            former_names: &[],
            children: &[],
            variants: &[],
        },
    ];
    // A record borrows its defaults for as long as the plugin image lives; the
    // derive leaks them for that reason, and so does this fixture.
    let defaults: &'static [u8] = Vec::leak(
        acacia_binary::binary_value::encode_table(&acacia_binary::Table::from([(
            DAMAGE_FIELD.to_owned(),
            acacia_binary::Value::Integer(7),
        )]))
        .unwrap(),
    );
    let records = [acacia_script_host::registry::records::DataRecord {
        name: DATA_NAME,
        size: std::mem::size_of::<u32>(),
        align: std::mem::align_of::<u32>(),
        construct: acacia_script_host::export::construct_thunk::<u32>,
        deserialize: acacia_script_host::export::deserialize_thunk::<u32>,
        fields: &FIELDS,
        field_defaults: defaults,
    }];
    let mut data = acacia_script_host::registry::NativeDataRegistry::new();
    data.register_records(&records).unwrap();

    let project = tempfile::tempdir().unwrap();
    let scripts_dir = project.path().join("builds/editor/debug/scripts-native");
    native_play::write_registries(None, Some(&data), &scripts_dir).unwrap();

    let written = read_native_data_manifest(project.path());
    assert_eq!(written["types"][0]["fullName"], DATA_NAME);
    assert_eq!(written["types"][0]["name"], DATA_NAME);
    assert_eq!(
        written["types"][0]["typeId"],
        acacia_scripting_core::ScriptTypeId::from_name(DATA_NAME).value()
    );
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

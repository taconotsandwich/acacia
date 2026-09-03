#[test]
fn native_plugin_filenames_are_target_aware() {
    assert_eq!(
        dylib_filename_for_target("my-plugin", TargetPlatform::Windows).unwrap(),
        "my_plugin.dll"
    );
    assert_eq!(
        dylib_filename_for_target("my-plugin", TargetPlatform::MacOS).unwrap(),
        "libmy_plugin.dylib"
    );
    assert_eq!(
        dylib_filename_for_target("my-plugin", TargetPlatform::Linux).unwrap(),
        "libmy_plugin.so"
    );
    assert_eq!(
        dylib_filename_for_target("my-plugin", TargetPlatform::Android).unwrap(),
        "libmy_plugin.so"
    );
}

#[test]
fn mingw_toolchain_is_required_only_for_windows_gnu_cross_builds() {
    assert!(windows_gnu_cross_toolchain_required(
        "x86_64-pc-windows-gnu",
        "macos",
        ""
    ));
    assert!(windows_gnu_cross_toolchain_required(
        "x86_64-pc-windows-gnu",
        "linux",
        "gnu"
    ));
    assert!(!windows_gnu_cross_toolchain_required(
        "x86_64-pc-windows-gnu",
        "windows",
        "gnu"
    ));
    assert!(!windows_gnu_cross_toolchain_required(
        "x86_64-pc-windows-msvc",
        "windows",
        "msvc"
    ));
    assert!(windows_gnu_cross_toolchain_required(
        "x86_64-pc-windows-gnu",
        "windows",
        "msvc"
    ));
}

#[test]
fn windows_runtime_reuses_only_a_matching_gnu_host_abi() {
    assert!(runtime_target_abi_matches_host(
        TargetPlatform::Windows,
        "gnu"
    ));
    assert!(!runtime_target_abi_matches_host(
        TargetPlatform::Windows,
        "msvc"
    ));
    assert!(runtime_target_abi_matches_host(
        TargetPlatform::Linux,
        "gnu"
    ));
}

#[test]
fn native_plugin_server_build_exposes_the_standard_role_contract() {
    let manifest: toml::Value = toml::from_str(
        r#"
[package]
name = "server-aware"
version = "0.1.0"

[features]
server = []
"#,
    )
    .unwrap();
    let mut command = std::process::Command::new("cargo");

    configure_native_plugin_server_build(&mut command, &manifest, true);

    let args = command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    assert_eq!(args, ["--no-default-features", "--features", "server"]);
    assert!(command
        .get_envs()
        .any(|(key, value)| { key == "ACACIA_SERVER" && value.is_some_and(|value| value == "1") }));
}

#[test]
fn native_plugin_client_build_removes_an_inherited_server_role() {
    let manifest: toml::Value = toml::from_str(
        r#"
[package]
name = "client-plugin"
version = "0.1.0"
"#,
    )
    .unwrap();
    let mut command = std::process::Command::new("cargo");

    configure_native_plugin_server_build(&mut command, &manifest, false);

    assert_eq!(command.get_args().count(), 0);
    assert!(command
        .get_envs()
        .any(|(key, value)| key == "ACACIA_SERVER" && value.is_none()));
}

#[test]
fn renamed_dylib_dependency_key_is_found() {
    let manifest: toml::Value = toml::from_str(
        r#"
[dependencies]
loader = { package = "acacia-dylib", path = "/engine/acacia-dylib" }
"#,
    )
    .unwrap();

    // The generated inspection crate carries acacia-dylib only for a plugin
    // that names it, whatever the plugin chose to call the dependency.
    assert_eq!(
        native_plugins::dylib_dependency_key(&manifest),
        Some("loader")
    );
    assert_eq!(
        native_plugins::dylib_dependency_key(&toml::Value::Table(toml::map::Map::new())),
        None
    );
}

#[test]
fn role_neutral_native_plugin_does_not_require_a_server_feature() {
    let manifest: toml::Value = toml::from_str(
        r#"
[package]
name = "role-neutral"
version = "0.1.0"
"#,
    )
    .unwrap();
    let mut command = std::process::Command::new("cargo");

    configure_native_plugin_server_build(&mut command, &manifest, true);

    assert_eq!(command.get_args().count(), 0);
    assert!(command
        .get_envs()
        .any(|(key, value)| { key == "ACACIA_SERVER" && value.is_some_and(|value| value == "1") }));
}

#[test]
fn native_plugin_artifact_paths_include_target_triple() {
    let crate_dir = PathBuf::from("/project/plugins/my-plugin");

    assert_eq!(
        native_plugin_dylib_output_path(
            &crate_dir,
            "my-plugin",
            TargetPlatform::Linux,
            "x86_64-unknown-linux-gnu",
            "debug",
        )
        .unwrap(),
        crate_dir
            .join("target")
            .join("x86_64-unknown-linux-gnu")
            .join("debug")
            .join("libmy_plugin.so")
    );
    assert_eq!(
        native_plugin_dylib_output_path(
            &crate_dir,
            "my-plugin",
            TargetPlatform::Windows,
            "x86_64-pc-windows-gnu",
            "release"
        )
        .unwrap(),
        crate_dir
            .join("target")
            .join(TargetPlatform::Windows.fixed_rust_target().unwrap())
            .join("release")
            .join("my_plugin.dll")
    );
}

#[test]
fn native_plugin_snapshots_isolate_client_and_server_artifacts() {
    let dir = tempfile::tempdir().unwrap();
    let shared = dir.path().join("plugin/target/libplugin.dylib");
    let client = dir.path().join("client/plugins/libplugin.dylib");
    let server = dir.path().join("server/plugins/libplugin.dylib");
    std::fs::create_dir_all(shared.parent().unwrap()).unwrap();

    std::fs::write(&shared, b"client-plugin").unwrap();
    snapshot_native_plugin_artifact(&shared, &client).unwrap();
    std::fs::write(&shared, b"server-plugin").unwrap();
    snapshot_native_plugin_artifact(&shared, &server).unwrap();

    assert_eq!(std::fs::read(client).unwrap(), b"client-plugin");
    assert_eq!(std::fs::read(server).unwrap(), b"server-plugin");
}

#[test]
fn native_plugin_build_lock_covers_shared_target_artifact() {
    let dir = tempfile::tempdir().unwrap();
    let first =
        acquire_native_plugin_build_lock(dir.path(), "x86_64-unknown-linux-gnu", "release")
            .unwrap();
    let second = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(
            dir.path()
                .join("target/.acacia-native-plugin-x86_64-unknown-linux-gnu-release.lock"),
        )
        .unwrap();

    assert!(second.try_lock().is_err());
    drop(first);
    second.try_lock().unwrap();
}

#[test]
fn rust_scripting_requires_one_native_script_host() {
    validate_rust_script_product(true, TargetPlatform::MacOS, false, 1).unwrap();
    assert!(validate_rust_script_product(true, TargetPlatform::MacOS, false, 0).is_err());
    assert!(validate_rust_script_product(true, TargetPlatform::MacOS, false, 2).is_err());
    assert!(validate_rust_script_product(false, TargetPlatform::MacOS, false, 1).is_err());
    assert!(validate_rust_script_product(true, TargetPlatform::Web, false, 1).is_err());
}

/// A packed world that instances an imported model by its `#`-fragment path must
/// expand from the exact per-target output recorded in the import manifest
/// rather than ENOENT on the fragment path.
#[test]
fn pack_nodes_expands_imported_model_fragment_instance() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-import-gltf"]
"#,
    )
    .unwrap();
    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let catalog =
        acacia_asset::ImporterCatalog::new(vec![acacia_asset::ImporterCatalogEntry::new(
            acacia_asset::ImporterDeclaration::new(
                acacia_asset::ImporterMetadata::new(
                    "gltf",
                    "test-binding",
                    "acacia-import-gltf",
                    ["gltf", "glb"],
                    acacia_asset::ImportStage::Aggregate,
                ),
                acacia_asset::ImporterSettingsSchema::empty(),
            )
            .unwrap(),
            acacia_asset::ImporterImplementation::BuiltIn,
            "0.1.0",
        )
        .unwrap()])
        .unwrap();
    let mut asset_registry = acacia_asset::AssetRegistry::new();
    let source_id = catalog
        .register_imported_source(&mut asset_registry, "assets/hero.glb", "acacia.asset.model")
        .unwrap();
    let subasset_id = asset_registry
        .register_generated_subasset(source_id, "node.acacia", "acacia.node.nodeasset")
        .unwrap();
    write_project_registry(project_dir, &asset_registry.to_toml().unwrap());

    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "World"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000030"
name = "PlacedHero"
order = 0
dimension = "3d"
instance = "assets/hero.glb#node.acacia"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#,
    )
    .unwrap();

    let imported_node = acacia_node::parse_node_file(
        r#"[node_file]
id = "00000000-0000-0000-0000-0000000000a1"
name = "Hero"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000b1"
name = "Hero"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#,
    )
    .unwrap();
    let imported_bytes = acacia_node::binary::write_binary(&imported_node).unwrap();
    write_node_import_output(
        project_dir,
        &test_target(),
        source_id,
        subasset_id,
        "hero-node.bin",
        &imported_bytes,
    );

    super::assets::step_pack_nodes_with_catalog(&ctx, &catalog)
        .expect("packing a world with an imported-model fragment instance must expand it");

    let packed = ctx.build_dir.join("data").join("worlds").join("main.bin");
    let bytes = std::fs::read(&packed).expect("the world should be packed");
    let node_file = acacia_node::binary::read_binary(&bytes).expect("packed node file decodes");
    assert!(
        node_file
            .nodes
            .iter()
            .any(|node| node.name == "PlacedHero".into() && node.instance.is_none()),
        "the packed world carries the expanded instance root, not the unresolved fragment"
    );
}

/// Write a plugin crate whose `[dependencies]` are exactly `entries`.
fn plugin_manifest_with_dependencies(dir: &Path, entries: &[(&str, &Path)]) {
    let dependencies = entries
        .iter()
        .map(|(name, path)| format!("{name} = {{ path = \"{}\" }}\n", path.display()))
        .collect::<String>();
    std::fs::write(
        dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"game-scripts\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\
             [workspace]\n[lib]\ncrate-type = [\"cdylib\", \"rlib\"]\n[dependencies]\n{dependencies}"
        ),
    )
    .unwrap();
}

#[test]
fn a_plugin_anchored_to_this_checkout_earns_no_engine_checkout_note() {
    let dir = tempfile::tempdir().unwrap();
    let engine = workspace_root().join("crates");
    plugin_manifest_with_dependencies(
        dir.path(),
        &[
            ("acacia-dylib", &engine.join("acacia-dylib")),
            ("acacia-script-rs", &engine.join("acacia-script-rs")),
        ],
    );
    let error = CliError::Other("cargo said no".to_string());
    assert_eq!(
        native_plugins::explain_engine_checkout(dir.path(), error).to_string(),
        "cargo said no"
    );
}

#[test]
fn a_plugin_anchored_to_another_checkout_names_both_checkouts() {
    let dir = tempfile::tempdir().unwrap();
    let other = dir.path().join("other-acacia");
    std::fs::create_dir_all(other.join("crates/acacia-script-rs")).unwrap();
    let plugin = dir.path().join("game-scripts");
    std::fs::create_dir_all(&plugin).unwrap();
    plugin_manifest_with_dependencies(
        &plugin,
        &[
            (
                "acacia-dylib",
                &workspace_root().join("crates/acacia-dylib"),
            ),
            ("acacia-script-rs", &other.join("crates/acacia-script-rs")),
        ],
    );

    let raw = "failed to resolve native plugin 'game-scripts' dependency graph with cargo metadata:\n\
               error: package collision in the lockfile";
    let explained =
        native_plugins::explain_engine_checkout(&plugin, CliError::Other(raw.to_string()))
            .to_string();

    // Cargo's own text is kept - it is what a user searches for - and the cause
    // is added under it, naming both checkouts.
    assert!(explained.starts_with(raw), "{explained}");
    assert!(
        explained.contains(&std::fs::canonicalize(&other).unwrap().display().to_string()),
        "{explained}"
    );
    assert!(
        explained.contains(
            &std::fs::canonicalize(workspace_root())
                .unwrap()
                .display()
                .to_string()
        ),
        "{explained}"
    );
}

#[test]
fn a_path_dependency_that_is_not_an_engine_crate_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let vendored = dir.path().join("vendor/crates/quest-pathfinding");
    std::fs::create_dir_all(&vendored).unwrap();
    let plugin = dir.path().join("game-scripts");
    std::fs::create_dir_all(&plugin).unwrap();
    plugin_manifest_with_dependencies(
        &plugin,
        &[
            (
                "acacia-script-rs",
                &workspace_root().join("crates/acacia-script-rs"),
            ),
            ("quest-pathfinding", &vendored),
        ],
    );
    let error = CliError::Other("cargo said no".to_string());
    assert_eq!(
        native_plugins::explain_engine_checkout(&plugin, error).to_string(),
        "cargo said no"
    );
}

/// A plugin fixture for the generated inspection crate's renderers.
fn inspection_plugin(manifest: &str) -> acacia_project::native_plugins::ResolvedNativePlugin {
    acacia_project::native_plugins::ResolvedNativePlugin {
        key: "scripts".to_string(),
        package_name: "game-scripts".to_string(),
        library_name: "game_scripts".to_string(),
        crate_dir: PathBuf::from("/project/game-scripts"),
        cargo_manifest: toml::from_str(manifest).unwrap(),
    }
}

#[test]
fn native_plugins_inspection_crate_sits_under_the_plugin_target_directory() {
    assert_eq!(
        script_manifest_inspect::inspection_crate_dir(
            Path::new("/project/game-scripts"),
            "x86_64-unknown-linux-gnu",
            "debug",
        ),
        PathBuf::from(
            "/project/game-scripts/target/acacia-script-inspect/x86_64-unknown-linux-gnu/debug"
        ),
        "one generated crate per plugin, triple and profile, beside the artifacts"
    );
    assert_eq!(
        script_manifest_inspect::inspection_binary_name(TargetPlatform::Windows),
        "acacia-script-manifest-inspect.exe"
    );
    assert_eq!(
        script_manifest_inspect::inspection_binary_name(TargetPlatform::Linux),
        "acacia-script-manifest-inspect"
    );
}

#[test]
fn native_plugins_inspection_requires_a_linkable_plugin_library() {
    // A dev/editor plugin is a cdylib, but a cdylib alone is a final artifact:
    // the inspection image links the plugin's scripts, so it needs an rlib.
    let cdylib_only = inspection_plugin(
        "[package]\nname = \"game-scripts\"\n[lib]\ncrate-type = [\"cdylib\"]\n",
    );
    assert!(!script_manifest_inspect::declares_linkable_lib(
        &cdylib_only.cargo_manifest
    ));

    let both = inspection_plugin(
        "[package]\nname = \"game-scripts\"\n[lib]\ncrate-type = [\"cdylib\", \"rlib\"]\n",
    );
    assert!(script_manifest_inspect::declares_linkable_lib(
        &both.cargo_manifest
    ));

    // No `[lib].crate-type` at all is cargo's default `lib`, which links.
    let default = inspection_plugin("[package]\nname = \"game-scripts\"\n");
    assert!(script_manifest_inspect::declares_linkable_lib(
        &default.cargo_manifest
    ));
}

#[test]
fn native_plugins_inspection_crate_links_the_plugin_and_the_child() {
    let plugin = inspection_plugin(
        "[package]\nname = \"game-scripts\"\n[lib]\ncrate-type = [\"cdylib\", \"rlib\"]\n\
         [dependencies]\ndylib = { package = \"acacia-dylib\", path = \"/engine/acacia-dylib\" }\n",
    );

    let manifest = script_manifest_inspect::render_cargo_toml(&plugin, false);

    assert!(
        manifest.contains("[workspace]"),
        "the generated crate belongs to no workspace above it: {manifest}"
    );
    assert!(
        manifest.contains("game-scripts = { path = \"/project/game-scripts\" }"),
        "the plugin is a path dependency: {manifest}"
    );
    assert!(
        manifest.contains("acacia-play-child = { path =")
            && manifest.contains("default-features = false }"),
        "only the child's manifest half is linked: {manifest}"
    );
    // The no-std host case used to select these through the plugin's own
    // `--features`; from inside this graph they arrive by feature unification.
    assert!(
        manifest.contains("acacia-script-rs = { path =")
            && manifest.contains("features = [\"std\", \"plugin\"] }"),
        "the script host is linked with std and its record slices: {manifest}"
    );
    assert!(
        manifest.contains("acacia-dylib = { path ="),
        "a plugin that names acacia-dylib gets its std feature too: {manifest}"
    );

    let main = script_manifest_inspect::render_main_rs(&plugin);
    assert!(
        main.contains("extern crate game_scripts;"),
        "the plugin library must be a linker input: {main}"
    );
    assert!(
        main.contains("Command::parse") && main.contains("emit_script_manifests"),
        "the image answers the child's own command line: {main}"
    );
}

#[test]
fn native_plugins_inspection_crate_selects_the_server_feature() {
    let plugin = inspection_plugin(
        "[package]\nname = \"game-scripts\"\n[features]\nserver = []\n\
         [lib]\ncrate-type = [\"cdylib\", \"rlib\"]\n",
    );

    let client = script_manifest_inspect::render_cargo_toml(&plugin, false);
    assert!(client.contains("game-scripts = { path = \"/project/game-scripts\" }"));

    let server = script_manifest_inspect::render_cargo_toml(&plugin, true);
    assert!(
        server.contains(
            "game-scripts = { path = \"/project/game-scripts\", default-features = false, \
             features = [\"server\"] }"
        ),
        "the dedicated-server graph inspects the plugin's server shape: {server}"
    );

    // A plugin with no `server` feature is role-neutral on both sides.
    let neutral = inspection_plugin("[package]\nname = \"game-scripts\"\n");
    assert!(script_manifest_inspect::render_cargo_toml(&neutral, true)
        .contains("game-scripts = { path = \"/project/game-scripts\" }"));
}

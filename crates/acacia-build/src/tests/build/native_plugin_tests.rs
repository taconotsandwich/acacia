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
fn script_inspection_runs_on_the_target_only_when_it_is_this_host() {
    let host = TargetPlatform::detect_host();
    assert_eq!(inspection_runs_on_target(false, host), host.is_native_host());
    assert!(!inspection_runs_on_target(true, host));
    for target in [
        TargetPlatform::Android,
        TargetPlatform::Ios,
        TargetPlatform::IosSimulator,
        TargetPlatform::Web,
        TargetPlatform::Bare,
    ] {
        assert!(!inspection_runs_on_target(false, target), "{target:?}");
    }
}

#[test]
fn windows_runtime_reuses_only_a_matching_gnu_host_abi() {
    assert!(runtime_target_abi_matches_host(TargetPlatform::Windows, "gnu"));
    assert!(!runtime_target_abi_matches_host(TargetPlatform::Windows, "msvc"));
    assert!(runtime_target_abi_matches_host(TargetPlatform::Linux, "gnu"));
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

    configure_native_plugin_build(&mut command, &manifest, &Default::default(), RuntimeRole::Server);

    let args = command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    assert_eq!(args, ["--no-default-features", "--features", "server"]);
    assert!(
        command
            .get_envs()
            .any(|(key, value)| { key == "ACACIA_SERVER" && value.is_some_and(|value| value == "1") })
    );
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

    configure_native_plugin_build(&mut command, &manifest, &Default::default(), RuntimeRole::Client);

    assert_eq!(command.get_args().count(), 0);
    assert!(
        command
            .get_envs()
            .any(|(key, value)| key == "ACACIA_SERVER" && value.is_none())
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

    configure_native_plugin_build(&mut command, &manifest, &Default::default(), RuntimeRole::Server);

    assert_eq!(command.get_args().count(), 0);
    assert!(
        command
            .get_envs()
            .any(|(key, value)| { key == "ACACIA_SERVER" && value.is_some_and(|value| value == "1") })
    );
}

#[test]
fn the_native_plugin_build_lock_is_kept_in_the_target_directory_per_triple_and_profile() {
    let directory = tempfile::tempdir().unwrap();
    let target_dir = directory.path().join("target dir");
    let _lock = acquire_native_plugin_build_lock(
        &target_dir,
        "x86_64-unknown-linux-gnu",
        "debug",
        None,
        &|| false,
    )
    .unwrap();
    assert!(
        target_dir
            .join(".acacia-native-plugin-x86_64-unknown-linux-gnu-debug.lock")
            .is_file()
    );
}

#[test]
fn native_plugin_artifact_paths_include_target_triple() {
    let target_dir = camino::Utf8Path::new("/遊戲 project/target");

    assert_eq!(
        native_plugin_dylib_output_path(
            target_dir,
            "my-plugin",
            TargetPlatform::Linux,
            "x86_64-unknown-linux-gnu",
            "debug",
        )
        .unwrap(),
        target_dir
            .join("x86_64-unknown-linux-gnu")
            .join("debug")
            .join("libmy_plugin.so")
    );
    assert_eq!(
        native_plugin_dylib_output_path(
            target_dir,
            "my-plugin",
            TargetPlatform::Windows,
            "x86_64-pc-windows-gnu",
            "release"
        )
        .unwrap(),
        target_dir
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
        acquire_native_plugin_build_lock(dir.path(), "x86_64-unknown-linux-gnu", "release", None, &|| false).unwrap();
    let second = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(
            dir.path()
                .join(".acacia-native-plugin-x86_64-unknown-linux-gnu-release.lock"),
        )
        .unwrap();

    let Err(TryLockError::WouldBlock(second)) = FileLock::try_lock(second) else {
        panic!("the first build must hold the lock");
    };
    drop(first);
    FileLock::try_lock(second).unwrap();
}

#[test]
fn rust_scripting_requires_one_native_script_host() {
    let scripting = acacia_engine_packages::resolve_engine_packages(["acacia-script-rs"]).unwrap();
    validate_rust_script_product(&scripting, TargetPlatform::MacOS, RuntimeRole::Client, 1).unwrap();
    assert!(validate_rust_script_product(&scripting, TargetPlatform::MacOS, RuntimeRole::Client, 0).is_err());
    validate_rust_script_product(&scripting, TargetPlatform::MacOS, RuntimeRole::Client, 2).unwrap();
    assert!(validate_rust_script_product(&scripting, TargetPlatform::Web, RuntimeRole::Client, 1).is_err());

    let core = acacia_engine_packages::resolve_engine_packages(std::iter::empty::<&str>()).unwrap();
    validate_rust_script_product(&core, TargetPlatform::MacOS, RuntimeRole::Client, 0).unwrap();
    assert!(validate_rust_script_product(&core, TargetPlatform::MacOS, RuntimeRole::Client, 1).is_err());
}

/// `acacia-editor` requires the Rust Scripting package, so a project whose
/// scripts are all C# has it enabled without having asked for it.
#[test]
fn rust_scripting_another_package_requires_needs_no_script_plugin() {
    let editor = acacia_engine_packages::resolve_engine_packages(["acacia-editor"]).unwrap();
    assert!(editor.contains("acacia-script-rs"));

    validate_rust_script_product(&editor, TargetPlatform::MacOS, RuntimeRole::Client, 0).unwrap();
    validate_rust_script_product(&editor, TargetPlatform::MacOS, RuntimeRole::Client, 1).unwrap();
}

/// A packed world that instances an imported model by its `#`-fragment path must
/// expand from the exact per-target output recorded in the import manifest
/// rather than ENOENT on the fragment path.
#[cfg(feature = "acacia-import-gltf")]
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
    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let catalog = acacia_asset::ImporterCatalog::new(vec![
        acacia_asset::ImporterCatalogEntry::new(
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
        .unwrap(),
    ])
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
        format!(
            r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "World"
format_version = {NODE_FORMAT}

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
"#
        ),
    )
    .unwrap();

    let imported_node = acacia_node::parse_node_file(&format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-0000000000a1"
name = "Hero"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-0000000000b1"
name = "Hero"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    ))
    .unwrap();
    let imported_bytes = acacia_node::binary::write::write_binary(&imported_node).unwrap();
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

    let packed = ctx.paths.product_dir().join("data").join("worlds").join("main.bin");
    let bytes = std::fs::read(&packed).expect("the world should be packed");
    let node_file = acacia_node::binary::read::read_binary(&bytes).expect("packed node file decodes");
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
    let engine = acacia_paths::engine_source_root().join("crates");
    plugin_manifest_with_dependencies(
        dir.path(),
        &[
            ("acacia-dylib", &engine.join("acacia-dylib")),
            ("acacia-script-rs", &engine.join("acacia-script-rs")),
        ],
    );
    let error = BuildError::IO(std::io::Error::other("cargo said no"));
    assert_eq!(
        native_plugins::explain_engine_checkout(&acacia_paths::engine_source_root(), dir.path(), error).to_string(),
        "cargo said no"
    );
}

#[test]
fn a_plugin_anchored_to_another_checkout_names_both_checkouts() {
    let dir = tempfile::tempdir().unwrap();
    let other = dir.path().join("other-acacia");
    std::fs::create_dir_all(other.join("crates/acacia-script-rs")).unwrap();
    let plugin = dir.path().join("assets/scripts/rust");
    std::fs::create_dir_all(&plugin).unwrap();
    plugin_manifest_with_dependencies(
        &plugin,
        &[
            ("acacia-dylib", &acacia_paths::engine_source_root().join("crates/acacia-dylib")),
            ("acacia-script-rs", &other.join("crates/acacia-script-rs")),
        ],
    );

    let raw = "failed to resolve native plugin 'game-scripts' dependency graph with cargo metadata:\n\
               error: package collision in the lockfile";
    let explained = native_plugins::explain_engine_checkout(
        &acacia_paths::engine_source_root(),
        &plugin,
        BuildError::IO(std::io::Error::other(raw)),
    )
    .to_string();

    // Cargo's own text is kept - it is what a user searches for - and the cause
    // is added under it, naming both checkouts.
    assert!(explained.starts_with(raw), "{explained}");
    assert!(
        explained.contains(&std::fs::canonicalize(&other).unwrap().display().to_string()),
        "{explained}"
    );
    assert!(
        explained.contains(&std::fs::canonicalize(acacia_paths::engine_source_root()).unwrap().display().to_string()),
        "{explained}"
    );
}

#[test]
fn a_path_dependency_that_is_not_an_engine_crate_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let vendored = dir.path().join("vendor/crates/quest-pathfinding");
    std::fs::create_dir_all(&vendored).unwrap();
    let plugin = dir.path().join("assets/scripts/rust");
    std::fs::create_dir_all(&plugin).unwrap();
    plugin_manifest_with_dependencies(
        &plugin,
        &[
            ("acacia-script-rs", &acacia_paths::engine_source_root().join("crates/acacia-script-rs")),
            ("quest-pathfinding", &vendored),
        ],
    );
    let error = BuildError::IO(std::io::Error::other("cargo said no"));
    assert_eq!(
        native_plugins::explain_engine_checkout(&acacia_paths::engine_source_root(), &plugin, error).to_string(),
        "cargo said no"
    );
}


#[test]
fn native_plugin_filenames_are_target_aware() {
    assert_eq!(
        dylib_filename_for_target("my-plugin", TargetPlatform::Windows),
        "my_plugin.dll"
    );
    assert_eq!(
        dylib_filename_for_target("my-plugin", TargetPlatform::MacOS),
        "libmy_plugin.dylib"
    );
    assert_eq!(
        dylib_filename_for_target("my-plugin", TargetPlatform::Linux),
        "libmy_plugin.so"
    );
    assert_eq!(
        dylib_filename_for_target("my-plugin", TargetPlatform::Android),
        "libmy_plugin.so"
    );
    assert_eq!(
        staticlib_filename_for_target("my-plugin", TargetPlatform::Windows),
        "libmy_plugin.a"
    );
    assert_eq!(
        staticlib_filename_for_target("my-plugin", TargetPlatform::Linux),
        "libmy_plugin.a"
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
fn windows_static_plugin_retention_uses_gnu_linker_syntax() {
    let runtime_build = include_str!("../../../../acacia-runtime/build.rs");

    assert!(runtime_build.contains("-Wl,-u,_acacia_manifest"));
    assert!(!runtime_build.contains("/INCLUDE:_acacia_manifest"));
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

/// Release plugin graphs must carry the host's panic strategy (mixed
/// abort/unwind across the staticlib/dylib boundary is undefined behavior);
/// default-unwind and dev builds must stay byte-identical to today.
#[test]
fn release_native_plugin_builds_carry_the_configured_panic_strategy() {
    use acacia_project::manifest::{BuildReleaseSection, PanicStrategy};

    let abort = BuildReleaseSection {
        panic: PanicStrategy::Abort,
        ..BuildReleaseSection::default()
    };
    let panic_env = |command: &std::process::Command| {
        command
            .get_envs()
            .find(|(key, _)| *key == "CARGO_PROFILE_RELEASE_PANIC")
            .map(|(_, value)| value.map(|value| value.to_string_lossy().into_owned()))
    };

    let mut command = std::process::Command::new("cargo");
    configure_native_plugin_panic_strategy(&mut command, true, &abort);
    assert_eq!(panic_env(&command), Some(Some("abort".to_string())));

    let mut command = std::process::Command::new("cargo");
    configure_native_plugin_panic_strategy(&mut command, true, &BuildReleaseSection::default());
    assert_eq!(panic_env(&command), None);
    assert_eq!(command.get_envs().count(), 0);

    // Dev builds never see the release knob, even when abort is configured.
    let mut command = std::process::Command::new("cargo");
    configure_native_plugin_panic_strategy(&mut command, false, &abort);
    assert_eq!(command.get_envs().count(), 0);
}

#[test]
fn native_plugin_artifact_paths_include_target_triple() {
    let crate_dir = PathBuf::from("/project/plugins/my-plugin");

    assert_eq!(
        native_plugin_dylib_output_path(&crate_dir, "my-plugin", TargetPlatform::Linux, "debug"),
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
            "release"
        ),
        crate_dir
            .join("target")
            .join(TargetPlatform::Windows.rust_target())
            .join("release")
            .join("my_plugin.dll")
    );
    assert_eq!(
        native_plugin_staticlib_output_path(&crate_dir, "my-plugin", TargetPlatform::MacOS),
        crate_dir
            .join("target")
            .join("aarch64-apple-darwin")
            .join("release")
            .join("libmy_plugin.a")
    );
}

#[test]
fn native_plugin_snapshots_isolate_client_and_server_artifacts() {
    let dir = tempfile::tempdir().unwrap();
    let shared = dir.path().join("plugin/target/libplugin.a");
    let client = dir.path().join("client/native-plugins/plugin/libplugin.a");
    let server = dir.path().join("server/native-plugins/plugin/libplugin.a");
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
        acquire_native_plugin_build_lock(dir.path(), TargetPlatform::Linux, "release").unwrap();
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

fn runtime_manifest_with_native_plugins(
    native_plugins: std::collections::HashMap<String, String>,
) -> RuntimeManifest {
    RuntimeManifest {
        project_name: "plugin-game".to_string(),
        graphics: RuntimeGraphicsManifest {
            backends: vec!["wgpu".to_string()],
            startup_backend: "auto".to_string(),
            device_preference: "auto".to_string(),
            software_adapter: "forbid".to_string(),
            adapter_index: None,
        },
        startup_world: None,
        startup_node_bin: None,
        max_save_slots: 1,
        persistence_encryption: "none".to_string(),
        persistence_integrity: "none".to_string(),
        persistence_secret_key_env: None,
        engine_packages: vec!["acacia-core".to_string()],
        project_settings: Vec::new(),
        isometric_angle: None,
        y_sort_scale: None,
        static_native_plugins: Vec::new(),
        native_plugins,
    }
}

#[test]
fn runtime_manifest_serialises_static_native_plugins() {
    let mut manifest = runtime_manifest_with_native_plugins(std::collections::HashMap::new());
    manifest.static_native_plugins = vec!["pathfinding".to_string(), "physics".to_string()];

    let toml = toml::to_string_pretty(&manifest).unwrap();
    assert!(
        toml.contains("static_native_plugins = [")
            && toml.contains("\"pathfinding\"")
            && toml.contains("\"physics\""),
        "runtime.toml should list static_native_plugins, got:\n{toml}"
    );

    let round_tripped: RuntimeManifest = toml::from_str(&toml).unwrap();
    assert_eq!(
        round_tripped.static_native_plugins,
        vec!["pathfinding".to_string(), "physics".to_string()]
    );
}

#[test]
fn runtime_manifest_omits_empty_static_native_plugins() {
    let manifest = runtime_manifest_with_native_plugins(std::collections::HashMap::new());

    let toml = toml::to_string_pretty(&manifest).unwrap();
    assert!(
        !toml.contains("static_native_plugins"),
        "empty static_native_plugins should be skipped, got:\n{toml}"
    );

    let round_tripped: RuntimeManifest = toml::from_str(&toml).unwrap();
    assert!(round_tripped.static_native_plugins.is_empty());
}

#[test]
fn runtime_manifest_serialises_native_plugins_table() {
    let mut native_plugins = std::collections::HashMap::new();
    native_plugins.insert(
        "pathfinding".to_string(),
        "plugins/libpathfinding.so".to_string(),
    );
    let manifest = runtime_manifest_with_native_plugins(native_plugins);

    let toml = toml::to_string_pretty(&manifest).unwrap();
    assert!(
        toml.contains("[native_plugins]"),
        "runtime.toml should contain a [native_plugins] table, got:\n{toml}"
    );
    assert!(
        toml.contains(r#"pathfinding = "plugins/libpathfinding.so""#),
        "runtime.toml should contain the plugin entry, got:\n{toml}"
    );

    let round_tripped: RuntimeManifest = toml::from_str(&toml).unwrap();
    assert_eq!(
        round_tripped
            .native_plugins
            .get("pathfinding")
            .map(String::as_str),
        Some("plugins/libpathfinding.so")
    );
}

#[test]
fn runtime_manifest_omits_empty_native_plugins_table() {
    let manifest = runtime_manifest_with_native_plugins(std::collections::HashMap::new());

    let toml = toml::to_string_pretty(&manifest).unwrap();
    assert!(
        !toml.contains("[native_plugins]"),
        "empty native_plugins should be skipped, got:\n{toml}"
    );

    let round_tripped: RuntimeManifest = toml::from_str(&toml).unwrap();
    assert!(round_tripped.native_plugins.is_empty());
}

/// A packed world that instances an imported model by its `#`-fragment path must
/// expand from the per-target import cache (`ctx.cache_dir/<profile>/<id>.bin`)
/// rather than ENOENT on the fragment path.
#[test]
fn pack_nodes_expands_imported_model_fragment_instance() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    let subasset_id = AssetId::new();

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

    // The importer would have cached the sub-asset's node file under the build's
    // target profile (`desktop` for a Linux target).
    let cache_path = project_dir
        .join(".acacia-cache")
        .join("desktop")
        .join(format!("{subasset_id}.bin"));
    std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
    std::fs::write(
        &cache_path,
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

    std::fs::write(
        project_dir.join("assets.registry"),
        format!(
            "schema = 1\n\n[[assets]]\nid = \"{subasset_id}\"\npath = \"assets/hero.glb#node.acacia\"\nkey = \"project://assets/hero.glb#node.acacia\"\ntype_name = \"Node\"\n"
        ),
    )
    .unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_pack_nodes(&ctx)
        .expect("packing a world with an imported-model fragment instance must expand it");

    let packed = ctx.build_dir.join("data").join("worlds").join("main.bin");
    let bytes = std::fs::read(&packed).expect("the world should be packed");
    let node_file = acacia_node::binary::read_binary(&bytes).expect("packed node file decodes");
    assert!(
        node_file
            .nodes
            .iter()
            .any(|node| node.name == "PlacedHero" && node.instance.is_none()),
        "the packed world carries the expanded instance root, not the unresolved fragment"
    );
}

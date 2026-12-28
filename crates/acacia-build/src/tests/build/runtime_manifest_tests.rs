fn write_settings_file(project_dir: &std::path::Path, relative: &str, content: &str) {
    let path = project_dir.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

fn decode_runtime_manifest(ctx: &BuildContext) -> RuntimeManifest {
    let bytes = std::fs::read(ctx.paths.product_dir().join("data/runtime.bin")).expect("runtime manifest should exist");
    acacia_loader::binary_manifest::from_bytes(&bytes).expect("runtime manifest should decode")
}

#[test]
fn packed_runtime_manifest_uses_acaprj_file_stem_as_project_name() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path().join("browser-quest");
    std::fs::create_dir(&project_dir).unwrap();
    std::fs::write(
        project_dir.join("browser-quest-remake.acaprj"),
        concat!(
            "[project]\n",
            "save_name = \"acacia-browser-quest\"\n",
            "[engine]\n",
            "version = \"0.1.0\"\n",
            "[engine.packages]\n",
            "enabled = []\n",
        ),
    )
    .unwrap();
    for role in [RuntimeRole::Client, RuntimeRole::Server] {
        let ctx = BuildContext::new(
            &project_dir,
            BuildProfile::Dev,
            TargetPlatform::detect_host(),
            role,
            None,
        )
        .unwrap();
        step_write_runtime_manifest(&ctx).unwrap();
        let manifest = decode_runtime_manifest(&ctx);
        assert_eq!(manifest.project_name, "browser-quest-remake");
        assert_eq!(manifest.save_name, "acacia-browser-quest");
    }

    // Without [project].save_name, runtime.bin carries the .acaprj stem as save_name.
    let no_save_dir = dir.path().join("plain-folder");
    std::fs::create_dir(&no_save_dir).unwrap();
    std::fs::write(
        no_save_dir.join("stem-only.acaprj"),
        "[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let ctx = BuildContext::new(
        &no_save_dir,
        BuildProfile::Dev,
        TargetPlatform::detect_host(),
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_write_runtime_manifest(&ctx).unwrap();
    let manifest = decode_runtime_manifest(&ctx);
    assert_eq!(manifest.project_name, "stem-only");
    assert_eq!(manifest.save_name, "stem-only");
}

#[test]
fn game_outputs_preserve_engine_identity() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("identity.acaprj"),
        "[project]\n[engine]\nversion = \"99.0.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let ctx = BuildContext::new(
        dir.path(),
        BuildProfile::Dev,
        TargetPlatform::detect_host(),
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_write_runtime_manifest(&ctx).unwrap();
    write_runtime_build_receipt(&ctx, "acacia-runtime", "build", None).unwrap();
    let manifest = decode_runtime_manifest(&ctx);
    let receipt: RuntimeBuildReceipt =
        toml::from_str(&std::fs::read_to_string(ctx.paths.product_dir().join(RUNTIME_BUILD_RECEIPT)).unwrap()).unwrap();
    assert_eq!(manifest.engine_identity, ctx.engine_identity);
    assert_eq!(receipt.engine_identity, manifest.engine_identity);
    assert_ne!(manifest.engine_identity.version(), "99.0.0");
    let image = acacia_loader::ContentImageBuilder::new(acacia_loader::binary_manifest::encode(&manifest).unwrap());
    let encoded = image.encode().unwrap();
    let decoded = acacia_loader::ContentImage::from_bytes(&encoded).unwrap();
    assert_eq!(decoded.runtime_manifest().unwrap().engine_identity, ctx.engine_identity);
}

#[test]
fn runtime_manifest_points_to_packed_startup_node() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::create_dir_all(project_dir.join("assets/worlds/levels")).unwrap();
    std::fs::write(
        project_dir.join("test.acaprj"),
        r#"
[project]
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
[build]
startup_world = "assets/worlds/levels/start.acacia"
"#,
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/worlds/levels/start.acacia"),
        format!(
            r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "start"
format_version = {NODE_FORMAT}
"#
        ),
    )
    .unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::MacOS,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_pack_nodes(&ctx).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    assert!(ctx.paths.product_dir().join("data/worlds/levels/start.bin").exists());
    let manifest = decode_runtime_manifest(&ctx);
    assert_eq!(
        manifest.startup_world.as_deref(),
        Some("assets/worlds/levels/start.acacia")
    );
    assert_eq!(manifest.startup_node_bin.as_deref(), Some("worlds/levels/start.bin"));
    assert_eq!(manifest.max_save_slots, 10);
    assert_eq!(manifest.persistence_encryption, "none");
    assert_eq!(manifest.persistence_integrity, "none");
    assert_eq!(manifest.persistence_secret_key_env, None);
    assert_eq!(manifest.engine_packages, vec!["acacia-core".to_string()]);
    assert_eq!(manifest.graphics.device_preference, DevicePreference::Auto);
    assert_eq!(manifest.graphics.software_adapter, SoftwareAdapterPolicy::Forbid);
}

#[test]
fn runtime_manifest_carries_the_launch_values_sorted_by_key_for_every_role_and_target() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("launch-values.acaprj"),
        r#"
[project]
[engine.packages]
enabled = []

[launch]
"test.mode" = ""
"net.quic.identity" = "dev"
"net.listen" = " quic://0.0.0.0:7777"
"#,
    )
    .unwrap();
    for (target, role) in [
        (TargetPlatform::Linux, RuntimeRole::Client),
        (TargetPlatform::Linux, RuntimeRole::Server),
        (TargetPlatform::Web, RuntimeRole::Client),
        (TargetPlatform::Android, RuntimeRole::Client),
    ] {
        let ctx = BuildContext::new(dir.path(), BuildProfile::Dev, target, role, None).unwrap();
        step_write_runtime_manifest(&ctx).unwrap();
        assert_eq!(
            decode_runtime_manifest(&ctx).launch,
            [
                ("net.listen", " quic://0.0.0.0:7777"),
                ("net.quic.identity", "dev"),
                ("test.mode", ""),
            ]
            .map(|(key, value)| (key.to_string(), value.to_string()))
        );
    }
}

#[test]
fn runtime_manifest_carries_exact_adapter_selection() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("graphics-config.acaprj"),
        r#"
[project]
[engine.packages]
enabled = []

[graphics]
device_preference = "performance"
software_adapter = "require"
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::MacOS,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let manifest = decode_runtime_manifest(&ctx);
    assert_eq!(manifest.graphics.device_preference, DevicePreference::Performance);
    assert_eq!(manifest.graphics.software_adapter, SoftwareAdapterPolicy::Require);
}

#[test]
fn runtime_manifest_uses_assets_relative_startup_node_path() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::create_dir_all(project_dir.join("assets/scenes")).unwrap();
    std::fs::write(
        project_dir.join("scene-startup-test.acaprj"),
        r#"
[project]
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
[build]
startup_world = "assets/scenes/main.runtime.acacia"
"#,
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/scenes/main.runtime.acacia"),
        format!(
            r#"[node_file]
id = "00000000-0000-0000-0000-000000000011"
name = "main-runtime"
format_version = {NODE_FORMAT}
"#
        ),
    )
    .unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Web,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_pack_nodes(&ctx).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    assert!(ctx.paths.product_dir().join("data/scenes/main.runtime.bin").exists());
    let manifest = decode_runtime_manifest(&ctx);
    assert_eq!(
        manifest.startup_world.as_deref(),
        Some("assets/scenes/main.runtime.acacia")
    );
    assert_eq!(manifest.startup_node_bin.as_deref(), Some("scenes/main.runtime.bin"));
    assert_eq!(manifest.graphics.device_preference, DevicePreference::Auto);
    assert_eq!(manifest.graphics.software_adapter, SoftwareAdapterPolicy::Forbid);
}

#[test]
fn a_startup_world_outside_assets_is_neither_packed_nor_named_in_the_manifest() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("scenes")).unwrap();
    std::fs::write(
        dir.path().join("outside.acaprj"),
        "[project]\n[engine.packages]\nenabled = []\n\
         [build]\nstartup_world = \"scenes/main.acacia\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("scenes/main.acacia"),
        format!(
            "[node_file]\nid = \"00000000-0000-0000-0000-000000000012\"\n\
             name = \"main\"\nformat_version = {NODE_FORMAT}\n"
        ),
    )
    .unwrap();
    let ctx = BuildContext::new(
        dir.path(),
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();

    let refusal = "invalid startup_world: 'scenes/main.acacia' must be under assets/";
    assert_eq!(step_pack_nodes(&ctx).unwrap_err().to_string(), refusal);
    assert_eq!(step_write_runtime_manifest(&ctx).unwrap_err().to_string(), refusal);
    assert!(!ctx.paths.product_dir().join("data/runtime.bin").exists());
}

#[cfg(all(feature = "acacia-rendering2d", feature = "acacia-import-gltf"))]
#[test]
fn runtime_manifest_omits_platform_build_and_tooling_packages() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("web-runtime-platform-filter-test.acaprj"),
        r#"
[project]
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-rendering2d", "acacia-import-gltf", "acacia-platform-macos"]
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Web,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let manifest = decode_runtime_manifest(&ctx);
    assert!(manifest.engine_packages.iter().any(|i| i == "acacia-core"));
    assert!(manifest.engine_packages.iter().any(|i| i == "acacia-rendering2d"));
    assert!(!manifest.engine_packages.iter().any(|i| i == "acacia-platform-build"));
    assert!(!manifest.engine_packages.iter().any(|i| i == "acacia-platform-macos"));
    assert!(!manifest.engine_packages.iter().any(|i| i == "acacia-import-gltf"));
}

/// A server's `runtime.bin` lists its role's packages: the server-only HTTP
/// server joins the shared ones. Neither package needs a build-tool feature.
#[test]
fn runtime_manifest_lists_the_runtime_packages_of_the_role() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("roles.acaprj"),
        concat!(
            "[project]\n",
            "[engine.packages]\nenabled = [\"acacia-http-server\", \"acacia-platform-linux\"]\n",
        ),
    )
    .unwrap();

    let client = BuildContext::new(
        dir.path(),
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_write_runtime_manifest(&client).unwrap();
    assert_eq!(decode_runtime_manifest(&client).engine_packages, ["acacia-core", "acacia-http"]);

    let server = BuildContext::new(
        dir.path(),
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Server,
        None,
    )
    .unwrap();
    step_write_runtime_manifest(&server).unwrap();
    assert_eq!(
        decode_runtime_manifest(&server).engine_packages,
        ["acacia-core", "acacia-http", "acacia-http-server"]
    );
}

/// A client-only package is listed for the client and left out of the server,
/// whose host compiles none of its code.
#[cfg(all(feature = "acacia-rendering2d", feature = "acacia-physics2d"))]
#[test]
fn server_runtime_manifest_leaves_out_client_only_packages() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("roles.acaprj"),
        concat!(
            "[project]\n",
            "[engine.packages]\nenabled = [\"acacia-rendering2d\", \"acacia-physics2d\"]\n",
        ),
    )
    .unwrap();

    let client = BuildContext::new(
        dir.path(),
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_write_runtime_manifest(&client).unwrap();
    assert_eq!(
        decode_runtime_manifest(&client).engine_packages,
        [
            "acacia-core",
            "acacia-physics",
            "acacia-physics2d",
            "acacia-rendering",
            "acacia-rendering2d"
        ]
    );

    let server = BuildContext::new(
        dir.path(),
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Server,
        None,
    )
    .unwrap();
    step_write_runtime_manifest(&server).unwrap();
    assert_eq!(
        decode_runtime_manifest(&server).engine_packages,
        ["acacia-core", "acacia-physics", "acacia-physics2d"]
    );
}

#[cfg(feature = "acacia-persistence")]
#[test]
fn runtime_manifest_serialises_persistence_protection() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("protected-game.acaprj"),
        r#"
[project]
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    write_settings_file(
        project_dir,
        "settings/player/persistence.acaciadata",
        "max_save_slots = 5\nencryption = \"aes-256-gcm\"\nintegrity = \"hmac-sha256\"\nsecret_key_env = \"ACACIA_SAVE_KEY\"\n",
    );

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let manifest = decode_runtime_manifest(&ctx);
    assert_eq!(manifest.max_save_slots, 5);
    assert_eq!(manifest.persistence_encryption, "aes-256-gcm");
    assert_eq!(manifest.persistence_integrity, "hmac-sha256");
    assert_eq!(manifest.persistence_secret_key_env.as_deref(), Some("ACACIA_SAVE_KEY"));
}

#[cfg(feature = "acacia-persistence")]
#[test]
fn runtime_manifest_rejects_unknown_persistence_protection() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("bad-protection-game.acaprj"),
        r#"
[project]
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    write_settings_file(
        project_dir,
        "settings/player/persistence.acaciadata",
        "encryption = \"rot13\"\n",
    );

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let err = step_write_runtime_manifest(&ctx).unwrap_err();
    assert!(
        matches!(
            err,
            BuildError::Persistence(acacia_core::PersistenceError::InvalidData(ref msg))
                if msg.contains("unknown persistence encryption")
        ),
        "unexpected error: {err:?}"
    );
}

#[cfg(feature = "acacia-persistence")]
#[test]
fn runtime_manifest_rejects_protection_without_secret_env() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("missing-secret-game.acaprj"),
        r#"
[project]
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    write_settings_file(
        project_dir,
        "settings/player/persistence.acaciadata",
        "integrity = \"hmac-sha256\"\n",
    );

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let err = step_write_runtime_manifest(&ctx).unwrap_err();
    assert!(
        matches!(
            err,
            BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::PersistenceProtectionRequiresSecretKeyEnv
                )
        ),
        "unexpected error: {err:?}"
    );
}

#[test]
fn missing_csharp_project_still_creates_scripts_dir() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("test.acaprj"),
        r#"
[project]
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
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
    let stale_dir = ctx.paths.product_dir().join("scripts-native");
    std::fs::create_dir_all(&stale_dir).unwrap();
    std::fs::write(stale_dir.join("field_map.bin"), b"stale").unwrap();
    let scripts_dir = step_compile_csharp(&ctx).unwrap().scripts_dir;
    assert!(scripts_dir.exists());
    assert!(
        !scripts_dir.join("field_map.bin").exists(),
        "a project with no C# entry must not reuse stale script metadata"
    );
}

#[test]
fn missing_manifest_fails() {
    let dir = tempfile::tempdir().unwrap();
    let result = BuildContext::new(dir.path(), BuildProfile::Dev, TargetPlatform::Linux, RuntimeRole::Client, None);
    assert!(result.is_err());
}

#[test]
fn build_context_resolves_project_dir_to_absolute_path() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("test.acaprj"),
        r#"
[project]
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    // An absolute path with a trailing `.` component must be canonicalized so
    // every derived MSBuild and native build path stays anchored to the project.
    let noncanonical = dir.path().join(".");
    let ctx = BuildContext::new(
        &noncanonical,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();

    assert!(ctx.project_dir.is_absolute());
    assert_eq!(ctx.project_dir, dunce::canonicalize(dir.path()).unwrap());
    assert!(ctx.paths.product_dir().is_absolute());
    assert!(ctx.paths.cache_dir().is_absolute());
    assert!(ctx.asset_dir.is_absolute());
}

/// The provider-owned settings keys are catalog literals, since acacia-build
/// links each provider only with its package; every linked provider must still
/// be declared by a catalog package under its key.
#[test]
fn linked_settings_providers_own_their_literal_keys() {
    let keys: &[&str] = &[
        #[cfg(feature = "acacia-rendering")]
        <acacia_render::settings::AcaciaRenderPipelineAsset as acacia_app::SettingsProvider>::KEY,
        #[cfg(feature = "acacia-rendering")]
        <acacia_render::sort_layers::SortLayerSettings as acacia_app::SettingsProvider>::KEY,
        #[cfg(feature = "acacia-input")]
        <acacia_input::InputSettings as acacia_app::SettingsProvider>::KEY,
        #[cfg(feature = "acacia-audio")]
        <acacia_audio::AudioMixerSettings as acacia_app::SettingsProvider>::KEY,
        #[cfg(feature = "acacia-physics3d")]
        <acacia_physics3d::PhysicsSettings3D as acacia_app::SettingsProvider>::KEY,
        #[cfg(feature = "acacia-physics2d")]
        <acacia_physics2d::PhysicsSettings2D as acacia_app::SettingsProvider>::KEY,
        #[cfg(feature = "acacia-navigation3d")]
        <acacia_navigation::settings::NavigationSettings as acacia_app::SettingsProvider>::KEY,
        #[cfg(feature = "acacia-navigation3d")]
        <acacia_navigation3d::settings::NavigationSettings3D as acacia_app::SettingsProvider>::KEY,
        #[cfg(feature = "acacia-navigation2d")]
        <acacia_navigation2d::settings::NavigationSettings2D as acacia_app::SettingsProvider>::KEY,
    ];
    for key in keys {
        assert!(
            acacia_engine_packages::settings_provider_packages(key).next().is_some(),
            "settings key `{key}` is declared by no catalog package"
        );
    }
}

/// The provider-owned keys each package registered before the catalog declared
/// them: the catalog must give every role the same staged settings.
const CATALOG_SETTINGS_PROVIDER_ROWS: &[(&str, &[&str])] = &[
    ("navigation2d", &["acacia-navigation2d"]),
    ("input", &["acacia-input"]),
    ("audio_mixer", &["acacia-audio"]),
    ("video_filesystem", &["acacia-video"]),
    ("render_pipeline", &["acacia-rendering"]),
    ("sort_layers", &["acacia-rendering"]),
    ("physics3d", &["acacia-physics3d"]),
    ("physics2d", &["acacia-physics2d"]),
    ("navigation", &["acacia-navigation2d", "acacia-navigation3d"]),
    ("navigation3d", &["acacia-navigation3d"]),
];

#[test]
fn catalog_settings_providers_give_each_role_the_settings_it_always_staged() {
    let declared: std::collections::BTreeSet<&str> = acacia_engine_packages::catalog()
        .iter()
        .flat_map(|spec| spec.settings_providers.iter().copied())
        .collect();
    let expected: std::collections::BTreeSet<&str> =
        CATALOG_SETTINGS_PROVIDER_ROWS.iter().map(|(key, _)| *key).collect();
    assert_eq!(declared, expected);

    for role in [RuntimeRole::Client, RuntimeRole::Server] {
        for spec in acacia_engine_packages::catalog() {
            let from_catalog: std::collections::BTreeSet<&str> = declared
                .iter()
                .copied()
                .filter(|key| acacia_engine_packages::settings_provider_packages(key).any(|package| package == spec.id))
                .collect();
            let from_rows: std::collections::BTreeSet<&str> = CATALOG_SETTINGS_PROVIDER_ROWS
                .iter()
                .filter(|(_, packages)| packages.contains(&spec.id))
                .map(|(key, _)| *key)
                .collect();
            assert_eq!(
                from_catalog,
                from_rows,
                "{} keys differ for {role:?}",
                spec.id
            );
        }
        for (key, packages) in CATALOG_SETTINGS_PROVIDER_ROWS {
            let from_catalog: Vec<&str> = acacia_engine_packages::settings_provider_packages(key)
                .filter(|package| acacia_engine_packages::engine_package_runs_in_role(package, role.is_server()))
                .collect();
            let from_rows: Vec<&str> = packages
                .iter()
                .copied()
                .filter(|package| acacia_engine_packages::engine_package_runs_in_role(package, role.is_server()))
                .collect();
            assert_eq!(from_catalog, from_rows, "owners of {key} differ for {role:?}");
        }
    }
}

#[cfg(all(feature = "acacia-navigation2d", feature = "acacia-navigation3d"))]
#[test]
fn runtime_manifest_navigation_settings_follow_dimension_packages_for_both_roles() {
    for package in ["acacia-navigation2d", "acacia-navigation3d", "acacia-navigation"] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("navigation-settings.acaprj"),
            format!("[project]\n[engine.packages]\nenabled = [\"{package}\"]\n"),
        )
        .unwrap();
        let settings_path = "settings/project/navigation.acaciadata";
        write_settings_file(
            dir.path(),
            settings_path,
            "areas = [{ index = 2, name = \"Jump\", cost = 4.0 }]\n",
        );
        for ctx in [
            BuildContext::new(dir.path(), BuildProfile::Dev, TargetPlatform::Linux, RuntimeRole::Client, None).unwrap(),
            BuildContext::new(dir.path(), BuildProfile::Dev, TargetPlatform::Linux, RuntimeRole::Server, None).unwrap(),
        ] {
            step_copy_project_settings(&ctx).unwrap();
            step_write_runtime_manifest(&ctx).unwrap();
            let expected = package != "acacia-navigation";
            assert_eq!(ctx.paths.product_dir().join("data").join(settings_path).is_file(), expected);
            assert_eq!(
                decode_runtime_manifest(&ctx)
                    .project_settings
                    .iter()
                    .any(|path| path == settings_path),
                expected
            );
        }
    }
}

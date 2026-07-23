fn write_settings_file(project_dir: &std::path::Path, relative: &str, content: &str) {
    let path = project_dir.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

fn decode_runtime_manifest(ctx: &BuildContext) -> RuntimeManifest {
    let bytes = std::fs::read(ctx.build_dir.join("data/runtime.bin"))
        .expect("runtime manifest should exist");
    acacia_loader::binary_manifest::from_bytes(&bytes).expect("runtime manifest should decode")
}

#[test]
fn runtime_manifest_points_to_packed_startup_node() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::create_dir_all(project_dir.join("assets/worlds/levels")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "test"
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
        r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "start"
format_version = 1
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::MacOS).unwrap();
    step_pack_nodes(&ctx).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    assert!(ctx.build_dir.join("data/worlds/levels/start.bin").exists());
    let manifest = decode_runtime_manifest(&ctx);
    assert_eq!(
        manifest.startup_node_bin.as_deref(),
        Some("worlds/levels/start.bin")
    );
    assert_eq!(manifest.max_save_slots, 10);
    assert_eq!(manifest.persistence_encryption, "none");
    assert_eq!(manifest.persistence_integrity, "none");
    assert_eq!(manifest.persistence_secret_key_env, None);
    assert_eq!(manifest.engine_packages, vec!["acacia-core".to_string()]);
    assert_eq!(
        manifest.graphics.device_preference,
        GraphicsPreference::Auto
    );
    assert_eq!(
        manifest.graphics.software_adapter,
        SoftwareAdapterPolicy::Forbid
    );
}

#[test]
fn runtime_manifest_carries_exact_adapter_selection() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "graphics-config"
[engine.packages]
enabled = []

[graphics]
device_preference = "performance"
software_adapter = "require"
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::MacOS).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let manifest = decode_runtime_manifest(&ctx);
    assert_eq!(
        manifest.graphics.device_preference,
        GraphicsPreference::Performance
    );
    assert_eq!(
        manifest.graphics.software_adapter,
        SoftwareAdapterPolicy::Require
    );
}

#[test]
fn runtime_manifest_uses_assets_relative_startup_node_path() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::create_dir_all(project_dir.join("assets/scenes")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "scene-startup-test"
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
        r#"[node_file]
id = "00000000-0000-0000-0000-000000000011"
name = "main-runtime"
format_version = 1
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Web).unwrap();
    step_pack_nodes(&ctx).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    assert!(ctx.build_dir.join("data/scenes/main.runtime.bin").exists());
    let manifest = decode_runtime_manifest(&ctx);
    assert_eq!(
        manifest.startup_node_bin.as_deref(),
        Some("scenes/main.runtime.bin")
    );
    assert_eq!(
        manifest.graphics.device_preference,
        GraphicsPreference::Auto
    );
    assert_eq!(
        manifest.graphics.software_adapter,
        SoftwareAdapterPolicy::Forbid
    );
}

#[test]
fn runtime_manifest_omits_platform_build_and_tooling_packages() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "web-runtime-platform-filter-test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-render2d", "acacia-import-gltf", "acacia-platform-macos"]
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Web).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let manifest = decode_runtime_manifest(&ctx);
    assert!(manifest
        .engine_packages
        .contains(&"acacia-core".to_string()));
    assert!(manifest
        .engine_packages
        .contains(&"acacia-render2d".to_string()));
    assert!(!manifest
        .engine_packages
        .contains(&"acacia-platform-build".to_string()));
    assert!(!manifest
        .engine_packages
        .contains(&"acacia-platform-macos".to_string()));
    assert!(!manifest
        .engine_packages
        .contains(&"acacia-import-gltf".to_string()));
}

#[test]
fn runtime_manifest_serialises_isometric_angle_when_set() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "iso-game"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    write_settings_file(
        project_dir,
        "settings/project/rendering_2d.acaciadata",
        "isometric_angle = 30.0\ny_sort_scale = 100.0\n",
    );
    write_settings_file(
        project_dir,
        "settings/player/persistence.acaciadata",
        "max_save_slots = 7\n",
    );

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let manifest = decode_runtime_manifest(&ctx);
    assert_eq!(manifest.isometric_angle, Some(30.0));
    assert_eq!(manifest.y_sort_scale, Some(100.0));
    assert_eq!(manifest.max_save_slots, 7);
    assert_eq!(manifest.persistence_encryption, "none");
    assert_eq!(manifest.persistence_integrity, "none");
}

#[test]
fn runtime_manifest_omits_isometric_angle_when_not_set() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "plain-game"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let manifest = decode_runtime_manifest(&ctx);
    assert_eq!(manifest.isometric_angle, None);
    assert_eq!(manifest.y_sort_scale, None);
}

#[test]
fn runtime_settings_stage_project_and_player_but_not_user_scope() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        "[project]\nname = \"scoped\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    write_settings_file(
        project_dir,
        "settings/project/layers.acaciadata",
        "layer_names = \"Default\"\n",
    );
    write_settings_file(
        project_dir,
        "settings/player/player.acaciadata",
        "default_width = 1280\n",
    );
    write_settings_file(
        project_dir,
        "settings/user/editor.acaciadata",
        "grid_size = 32\n",
    );

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_copy_project_settings(&ctx).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    assert!(ctx
        .build_dir
        .join("data/settings/project/layers.acaciadata")
        .is_file());
    assert!(ctx
        .build_dir
        .join("data/settings/player/player.acaciadata")
        .is_file());
    assert!(!ctx.build_dir.join("data/settings/user").exists());

    let staged = std::fs::read(
        ctx.build_dir
            .join("data/settings/project/layers.acaciadata"),
    )
    .unwrap();
    assert!(
        staged.starts_with(b"AVAL"),
        "staged project settings must be baked to binary AVAL"
    );
    let acacia_binary::Value::Table(decoded) =
        acacia_binary::binary_value::decode(&staged).expect("baked settings must decode")
    else {
        panic!("baked settings root must be a table");
    };
    assert!(
        decoded.contains_key("layer_names"),
        "baked settings must preserve the authored key"
    );

    let manifest = decode_runtime_manifest(&ctx);
    assert!(manifest
        .project_settings
        .contains(&"settings/project/layers.acaciadata".to_string()));
    assert!(manifest
        .project_settings
        .contains(&"settings/player/player.acaciadata".to_string()));
    assert!(!manifest
        .project_settings
        .contains(&"settings/user/editor.acaciadata".to_string()));
}

#[test]
fn runtime_settings_skip_authoring_consumed_files() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        "[project]\nname = \"authored\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    write_settings_file(
        project_dir,
        "settings/project/input.acaciadata",
        "gamepad_deadzone = 0.25\n",
    );
    write_settings_file(
        project_dir,
        "settings/project/sort_layers.acaciadata",
        "order = [\"Default\", \"UI\"]\n",
    );
    write_settings_file(project_dir, "settings/project/tags.acaciadata", "");
    write_settings_file(
        project_dir,
        "settings/project/rendering_2d.acaciadata",
        "y_sort_scale = 100.0\n",
    );
    write_settings_file(project_dir, "settings/project/terrain.acaciadata", "");
    write_settings_file(
        project_dir,
        "settings/player/persistence.acaciadata",
        "max_save_slots = 3\n",
    );

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_copy_project_settings(&ctx).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let staged_project = ctx.build_dir.join("data/settings/project");
    assert!(staged_project.join("input.acaciadata").is_file());
    for consumed in [
        "sort_layers.acaciadata",
        "tags.acaciadata",
        "rendering_2d.acaciadata",
        "terrain.acaciadata",
    ] {
        assert!(
            !staged_project.join(consumed).exists(),
            "authoring-consumed '{consumed}' must not be staged"
        );
    }
    assert!(!ctx
        .build_dir
        .join("data/settings/player/persistence.acaciadata")
        .exists());

    let manifest = decode_runtime_manifest(&ctx);
    assert_eq!(
        manifest.project_settings,
        vec!["settings/project/input.acaciadata".to_string()],
        "the manifest must list only provider-owned settings"
    );
}

#[test]
fn runtime_manifest_serialises_persistence_protection() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "protected-game"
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

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let manifest = decode_runtime_manifest(&ctx);
    assert_eq!(manifest.max_save_slots, 5);
    assert_eq!(manifest.persistence_encryption, "aes-256-gcm");
    assert_eq!(manifest.persistence_integrity, "hmac-sha256");
    assert_eq!(
        manifest.persistence_secret_key_env.as_deref(),
        Some("ACACIA_SAVE_KEY")
    );
}

#[test]
fn runtime_manifest_rejects_unknown_persistence_protection() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "bad-protection-game"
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

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let err = step_write_runtime_manifest(&ctx).unwrap_err();
    assert!(err.to_string().contains("unknown persistence encryption"));
}

#[test]
fn runtime_manifest_rejects_protection_without_secret_env() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "missing-secret-game"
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

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let err = step_write_runtime_manifest(&ctx).unwrap_err();
    assert!(err.to_string().contains("requires secret_key_env"));
}

#[test]
fn missing_csharp_project_still_creates_scripts_dir() {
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
enabled = []
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let stale_dir = ctx.build_dir.join("scripts-native");
    std::fs::create_dir_all(&stale_dir).unwrap();
    std::fs::write(stale_dir.join("field_map.bin"), b"stale").unwrap();
    let scripts_dir = step_compile_csharp(&ctx).unwrap();
    assert!(scripts_dir.exists());
    assert!(
        !scripts_dir.join("field_map.bin").exists(),
        "a project with no C# entry must not reuse stale script metadata"
    );
}

#[test]
fn missing_manifest_fails() {
    let dir = tempfile::tempdir().unwrap();
    let result = BuildContext::new(dir.path(), BuildProfile::Dev, TargetPlatform::Linux);
    assert!(result.is_err());
}

#[test]
fn build_context_resolves_project_dir_to_absolute_path() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("acacia.toml"),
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

    // An absolute path with a trailing `.` component: verbatim, this reaches
    // msbuild as a `DirectoryBuildPropsPath` it resolves against the SDK dir.
    // BuildContext must absolutize/canonicalize it so the whole build stays
    // anchored to the project.
    let noncanonical = dir.path().join(".");
    let ctx = BuildContext::new(&noncanonical, BuildProfile::Dev, TargetPlatform::Linux).unwrap();

    assert!(ctx.project_dir.is_absolute());
    assert_eq!(ctx.project_dir, dir.path().canonicalize().unwrap());
    assert!(ctx.build_dir.is_absolute());
    assert!(ctx.cache_dir.is_absolute());
    assert!(ctx.asset_dir.is_absolute());
}

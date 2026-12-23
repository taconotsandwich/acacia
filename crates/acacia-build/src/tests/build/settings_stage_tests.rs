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
        "settings/project/render_layers.acaciadata",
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

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_copy_project_settings(&ctx).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    assert!(
        ctx.paths.product_dir()
            .join("data/settings/project/render_layers.acaciadata")
            .is_file()
    );
    assert!(
        ctx.paths.product_dir()
            .join("data/settings/player/player.acaciadata")
            .is_file()
    );
    assert!(!ctx.paths.product_dir().join("data/settings/user").exists());

    let staged = std::fs::read(
        ctx.paths.product_dir()
            .join("data/settings/project/render_layers.acaciadata"),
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
    assert!(
        manifest
            .project_settings
            .iter()
            .any(|i| i == "settings/project/render_layers.acaciadata")
    );
    assert!(
        manifest
            .project_settings
            .iter()
            .any(|i| i == "settings/player/player.acaciadata")
    );
    assert!(
        !manifest
            .project_settings
            .iter()
            .any(|i| i == "settings/user/editor.acaciadata")
    );
}

#[cfg(feature = "acacia-input")]
#[test]
fn runtime_settings_skip_authoring_consumed_files() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        "[project]\nname = \"authored\"\n[engine.packages]\nenabled = [\"acacia-input\"]\n",
    )
    .unwrap();
    write_settings_file(
        project_dir,
        "settings/project/input.acaciadata",
        "gamepad_deadzone = 0.25\n",
    );
    write_settings_file(project_dir, "settings/project/tags.acaciadata", "");
    write_settings_file(
        project_dir,
        "settings/player/persistence.acaciadata",
        "max_save_slots = 3\n",
    );

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_copy_project_settings(&ctx).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let staged_project = ctx.paths.product_dir().join("data/settings/project");
    assert!(staged_project.join("input.acaciadata").is_file());
    assert!(staged_project.join("tags.acaciadata").is_file());
    assert!(
        !ctx.paths.product_dir()
            .join("data/settings/player/persistence.acaciadata")
            .exists()
    );

    let manifest = decode_runtime_manifest(&ctx);
    assert_eq!(
        manifest.project_settings,
        vec![
            "settings/project/input.acaciadata".to_string(),
            "settings/project/tags.acaciadata".to_string()
        ],
        "the manifest must list only provider-owned settings"
    );
}

/// A build that enables one provider package must stage that provider's settings
/// plus every non-provider key, and skip the settings of provider packages it
/// leaves out -- so the player never receives a file it cannot decode at boot.
#[cfg(feature = "acacia-audio")]
#[test]
fn runtime_settings_skip_provider_settings_for_disabled_packages() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        "[project]\nname = \"partial\"\n[engine.packages]\nenabled = [\"acacia-audio\"]\n",
    )
    .unwrap();
    write_settings_file(
        project_dir,
        "settings/project/input.acaciadata",
        "gamepad_deadzone = 0.25\n",
    );
    write_settings_file(
        project_dir,
        "settings/project/audio_mixer.acaciadata",
        "master_volume = 1.0\n",
    );
    write_settings_file(
        project_dir,
        "settings/project/physics3d.acaciadata",
        "fixed_timestep = 0.016\n",
    );
    write_settings_file(
        project_dir,
        "settings/project/render_layers.acaciadata",
        "layer_names = \"Default\"\n",
    );
    write_settings_file(
        project_dir,
        "settings/project/custom_plugin.acaciadata",
        "value = 1\n",
    );
    write_settings_file(
        project_dir,
        "settings/project/video_filesystem.acaciadata",
        "roots = \"media\"\n",
    );

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_copy_project_settings(&ctx).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let staged_project = ctx.paths.product_dir().join("data/settings/project");
    for staged in [
        "audio_mixer.acaciadata",
        "render_layers.acaciadata",
        "custom_plugin.acaciadata",
    ] {
        assert!(
            staged_project.join(staged).is_file(),
            "'{staged}' must be staged"
        );
    }
    for skipped in [
        "input.acaciadata",
        "physics3d.acaciadata",
        "video_filesystem.acaciadata",
    ] {
        assert!(
            !staged_project.join(skipped).exists(),
            "disabled-provider '{skipped}' must not be staged"
        );
    }

    let manifest = decode_runtime_manifest(&ctx);
    for listed in [
        "settings/project/audio_mixer.acaciadata",
        "settings/project/render_layers.acaciadata",
        "settings/project/custom_plugin.acaciadata",
    ] {
        assert!(
            manifest.project_settings.iter().any(|i| i == listed),
            "manifest must list '{listed}'"
        );
    }
    for excluded in [
        "settings/project/input.acaciadata",
        "settings/project/physics3d.acaciadata",
        "settings/project/sort_layers.acaciadata",
        "settings/project/video_filesystem.acaciadata",
    ] {
        assert!(
            !manifest.project_settings.iter().any(|i| i == excluded),
            "manifest must not list '{excluded}'"
        );
    }
}

/// The filesystem-source policy is the one setting whose absence is not a
/// missing preference but an open sandbox, so it has to reach a player that
/// enabled video. A build that staged it for a player without `acacia-video`
/// would hard-fail at boot on a key no provider owns, which is the whole reason
/// the ownership table exists.
#[cfg(feature = "acacia-video")]
#[test]
fn runtime_settings_stage_the_video_filesystem_policy_for_a_video_build() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        "[project]\nname = \"player\"\n[engine.packages]\nenabled = [\"acacia-video\"]\n",
    )
    .unwrap();
    write_settings_file(
        project_dir,
        "settings/project/video_filesystem.acaciadata",
        "roots = \"media\"\n",
    );

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_copy_project_settings(&ctx).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    assert!(
        ctx.paths.product_dir()
            .join("data/settings/project/video_filesystem.acaciadata")
            .is_file()
    );
    assert!(
        decode_runtime_manifest(&ctx)
            .project_settings
            .iter()
            .any(|i| i == "settings/project/video_filesystem.acaciadata")
    );
}

/// A dedicated-server build registers no client-only provider (input), but keeps
/// providers whose packages carry a server runtime feature (physics3d), so only
/// the server-decodable settings stage.
#[cfg(all(feature = "acacia-input", feature = "acacia-physics3d"))]
#[test]
fn runtime_settings_skip_client_only_provider_settings_for_server_builds() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        "[project]\nname = \"server\"\n[engine.packages]\nenabled = [\"acacia-input\", \"acacia-physics3d\"]\n",
    )
    .unwrap();
    write_settings_file(
        project_dir,
        "settings/project/input.acaciadata",
        "gamepad_deadzone = 0.25\n",
    );
    write_settings_file(
        project_dir,
        "settings/project/physics3d.acaciadata",
        "fixed_timestep = 0.016\n",
    );

    let ctx =
        BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux, RuntimeRole::Server, None).unwrap();
    step_copy_project_settings(&ctx).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let staged_project = ctx.paths.product_dir().join("data/settings/project");
    assert!(
        staged_project.join("physics3d.acaciadata").is_file(),
        "physics3d stays: acacia-physics3d registers its provider on servers"
    );
    assert!(
        !staged_project.join("input.acaciadata").exists(),
        "input is client-only and must not stage for a server build"
    );

    let manifest = decode_runtime_manifest(&ctx);
    assert!(
        manifest
            .project_settings
            .iter()
            .any(|i| i == "settings/project/physics3d.acaciadata")
    );
    assert!(
        !manifest
            .project_settings
            .iter()
            .any(|i| i == "settings/project/input.acaciadata")
    );
}

#[test]
fn skipped_settings_notices_name_the_packages_that_register_the_provider_in_the_role() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        "[project]\nname = \"skipped\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    write_settings_file(
        project_dir,
        "settings/project/input.acaciadata",
        "gamepad_deadzone = 0.25\n",
    );
    write_settings_file(
        project_dir,
        "settings/project/navigation.acaciadata",
        "areas = []\n",
    );
    let sorted_notices = |ctx: &BuildContext| {
        let mut notices = super::runtime_manifest::project_settings_selection(ctx)
            .unwrap()
            .skipped_notices();
        notices.sort();
        notices
    };
    let navigation = "skipping settings/project/navigation.acaciadata: provider 'navigation' requires \
                      engine package(s) acacia-navigation2d, acacia-navigation3d not enabled for this build";

    let client = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    assert_eq!(
        sorted_notices(&client),
        [
            "skipping settings/project/input.acaciadata: provider 'input' requires engine package(s) \
             acacia-input not enabled for this build",
            navigation,
        ]
    );

    let server =
        BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux, RuntimeRole::Server, None).unwrap();
    assert_eq!(
        sorted_notices(&server),
        [
            "skipping settings/project/input.acaciadata: no player registers a settings provider for 'input'",
            navigation,
        ]
    );
}

#[cfg(feature = "acacia-input")]
#[test]
fn runtime_settings_stage_preserves_input_scheme_declaration_order() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::write(
        root.join("acacia.toml"),
        "[project]\nname=\"ordered-input\"\n[engine.packages]\nenabled=[\"acacia-input\"]\n",
    )
    .unwrap();
    write_settings_file(
        root,
        "settings/project/input.acaciadata",
        r#"
[input.schemes.Zulu]
requires = ["Gamepad"]
default = true
[input.schemes.Alpha]
requires = ["Keyboard", "Mouse"]
[input.schemes.Middle]
requires = ["TouchScreen"]
"#,
    );
    let context = BuildContext::new(root, BuildProfile::Dev, TargetPlatform::Linux, RuntimeRole::Client, None).unwrap();
    step_copy_project_settings(&context).unwrap();
    step_write_runtime_manifest(&context).unwrap();
    let bytes = std::fs::read(
        context
            .paths.product_dir()
            .join("data/settings/project/input.acaciadata"),
    )
    .unwrap();
    let table = acacia_app::settings::decode_settings_table(&bytes).unwrap();
    assert_eq!(
        acacia_app::settings::settings_table_key_order(&table, &["input", "schemes"]).unwrap(),
        ["Zulu", "Alpha", "Middle"]
    );
}

#[cfg(feature = "acacia-rendering2d")]
#[test]
fn runtime_settings_stage_sort_layers_for_rendering_client_only() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        "[project]\nname = \"render\"\n[engine.packages]\nenabled = [\"acacia-rendering2d\"]\n",
    )
    .unwrap();
    write_settings_file(
        project_dir,
        "settings/project/sort_layers.acaciadata",
        "type = \"SortLayerSettingsAsset\"\nlayers = [\"Default\", \"Foreground\", \"UI\"]\n",
    );

    let client = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_copy_project_settings(&client).unwrap();
    step_write_runtime_manifest(&client).unwrap();
    assert!(client.paths.product_dir().join("data/settings/project/sort_layers.acaciadata").is_file());
    assert!(
        decode_runtime_manifest(&client)
            .project_settings
            .iter()
            .any(|path| path == "settings/project/sort_layers.acaciadata")
    );

    let server = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Server,
        None,
    )
    .unwrap();
    step_copy_project_settings(&server).unwrap();
    step_write_runtime_manifest(&server).unwrap();
    assert!(!server.paths.product_dir().join("data/settings/project/sort_layers.acaciadata").exists());
    assert!(
        !decode_runtime_manifest(&server)
            .project_settings
            .iter()
            .any(|path| path == "settings/project/sort_layers.acaciadata")
    );
}

fn staged_settings_paths(data_dir: &std::path::Path) -> Vec<String> {
    let mut staged = Vec::new();
    for scope in ["project", "player", "user"] {
        let Ok(entries) = std::fs::read_dir(data_dir.join("settings").join(scope)) else {
            continue;
        };
        for entry in entries {
            staged.push(format!(
                "settings/{scope}/{}",
                entry.unwrap().file_name().to_str().unwrap()
            ));
        }
    }
    staged.sort();
    staged
}

/// The runtime manifest, the staged directory and the input validation lookup
/// read one selection, skip rules included: the authoring-consumed persistence
/// and testing files, user scope, files that are not `.acaciadata` and settings
/// whose provider package is not enabled are in none of them.
#[test]
fn manifest_staging_and_input_validation_share_one_settings_selection() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        "[project]\nname = \"selection\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    for (path, text) in [
        ("settings/project/render_layers.acaciadata", "layer_names = \"Default\"\n"),
        ("settings/project/input.acaciadata", "gamepad_deadzone = 0.25\n"),
        ("settings/project/audio_mixer.acaciadata", "master_volume = 1.0\n"),
        ("settings/project/notes.txt", "not settings\n"),
        ("settings/project/testing.acaciadata", "json_report = \"ci/results.json\"\n"),
        ("settings/player/player.acaciadata", "default_width = 1280\n"),
        ("settings/player/persistence.acaciadata", "max_save_slots = 4\n"),
        ("settings/user/editor.acaciadata", "grid_size = 32\n"),
    ] {
        write_settings_file(project_dir, path, text);
    }

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_copy_project_settings(&ctx).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let selection = super::runtime_manifest::project_settings_selection(&ctx).unwrap();
    let expected = vec![
        "settings/player/player.acaciadata".to_string(),
        "settings/project/render_layers.acaciadata".to_string(),
    ];
    assert_eq!(selection.manifest_paths(), expected);
    assert_eq!(decode_runtime_manifest(&ctx).project_settings, expected);
    assert_eq!(staged_settings_paths(&ctx.paths.product_dir().join("data")), expected);
    // The input validation lookup exists only in a build with the input package.
    #[cfg(feature = "acacia-input")]
    for path in &expected {
        assert!(selection.contains_manifest_path(path));
    }
    #[cfg(feature = "acacia-input")]
    assert!(!selection.contains_manifest_path("settings/project/input.acaciadata"));
}

/// With the owning package enabled, the input settings are selected, staged,
/// listed in the manifest and found by the input validation lookup.
#[cfg(feature = "acacia-input")]
#[test]
fn input_settings_are_selected_for_every_reader_when_the_input_package_is_enabled() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        "[project]\nname = \"selection\"\n[engine.packages]\nenabled = [\"acacia-input\"]\n",
    )
    .unwrap();
    write_settings_file(
        project_dir,
        "settings/project/input.acaciadata",
        "gamepad_deadzone = 0.25\n",
    );

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_copy_project_settings(&ctx).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let input = "settings/project/input.acaciadata";
    let selection = super::runtime_manifest::project_settings_selection(&ctx).unwrap();
    assert!(selection.contains_manifest_path(input));
    assert_eq!(decode_runtime_manifest(&ctx).project_settings, vec![input.to_string()]);
    assert_eq!(
        staged_settings_paths(&ctx.paths.product_dir().join("data")),
        vec![input.to_string()]
    );
}

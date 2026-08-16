#[test]
fn template_2d_writes_engine_packages() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("template-2d");

    create_project(
        &project_path,
        "template-2d",
        ScaffoldOptions {
            template_id: "2d-minimal".to_string(),
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    let manifest = crate::manifest::ProjectManifest::load(&project_path).unwrap();
    assert_eq!(
        manifest.engine.packages.enabled,
        vec!["acacia-rendering2d"],
        "2D minimal must declare only its direct renderer package"
    );
}

#[test]
fn template_2d_world_has_camera2d_node() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("template-2d-world");

    create_project(
        &project_path,
        "template-2d-world",
        ScaffoldOptions {
            template_id: "2d-minimal".to_string(),
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    let world = std::fs::read_to_string(project_path.join("assets/worlds/main.acacia")).unwrap();
    assert!(
        world.contains("[node.transform_2d]"),
        "2D world must use a 2D transform"
    );
    assert!(
        world.contains("[node.components.Camera2D]"),
        "2D world must contain a Camera2D component"
    );

    let parsed: Result<toml::Value, _> = toml::from_str(&world);
    assert!(parsed.is_ok(), "2D world must parse as valid TOML");
}

#[test]
fn template_default_world_has_camera3d_node() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("template-default-world");

    create_project(
        &project_path,
        "template-default-world",
        ScaffoldOptions {
            template_id: "3d-minimal".to_string(),
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    let world = std::fs::read_to_string(project_path.join("assets/worlds/main.acacia")).unwrap();
    assert!(
        world.contains("[node.transform_3d]"),
        "default 3D world must use a 3D transform"
    );
    assert!(
        world.contains("[node.components.Camera3D]"),
        "default 3D world must contain a Camera3D component so Play is not \
             a black Game View (finding N1)"
    );
    assert!(
        world.contains("[node.components.DirectionalLight3D]"),
        "default 3D world must seed a directional light"
    );

    let parsed: Result<toml::Value, _> = toml::from_str(&world);
    assert!(parsed.is_ok(), "default 3D world must parse as valid TOML");
}

#[test]
fn template_2d_skips_csharp_scaffolding() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("template-2d-no-cs");

    create_project(
        &project_path,
        "template-2d-no-cs",
        ScaffoldOptions {
            template_id: "2d-minimal".to_string(),
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    assert!(
        !project_path
            .join("assets/scripts/Template2dNoCs.csproj")
            .exists(),
        "2D template must not emit a .csproj"
    );
    assert!(
        !project_path
            .join("assets/scripts/SampleBehaviour.cs")
            .exists(),
        "2D template must not emit SampleBehaviour.cs"
    );
    assert!(
        !project_path.join("Template2dNoCs.sln").exists(),
        "2D template must not emit a .sln"
    );
    assert!(
        !project_path
            .join("assets/scripts/ProjectAudioBuses.g.cs")
            .exists(),
        "2D template must not emit ProjectAudioBuses.g.cs (no dotnet dep)"
    );
    assert!(
        !project_path
            .join("settings/project/audio_mixer.toml")
            .exists(),
        "2D template must not emit audio_mixer.toml (the C# bus generator's input)"
    );
    assert!(
        !project_path.join("Directory.Build.props").exists(),
        "2D template must not write Directory.Build.props"
    );
}

#[test]
fn template_2d_manifest_parses_with_engine_packages() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("template-2d-parse");

    create_project(
        &project_path,
        "template-2d-parse",
        ScaffoldOptions {
            template_id: "2d-minimal".to_string(),
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    let manifest = crate::manifest::ProjectManifest::load(&project_path).unwrap();
    let packages = manifest.resolve_engine_packages().unwrap();
    assert!(packages.contains("acacia-core"));
    assert!(!packages.contains("acacia-editor"));
    assert!(packages.contains("acacia-rendering"));
    assert!(packages.contains("acacia-rendering2d"));
    assert!(!packages.contains("acacia-navigation2d"));
    assert!(!packages.contains("acacia-rendering3d"));
}

#[test]
fn template_core_has_no_optional_packages_or_scripts() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("template-core");

    create_project(
        &project_path,
        "template-core",
        ScaffoldOptions {
            template_id: "core".to_string(),
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    let manifest = crate::manifest::ProjectManifest::load(&project_path).unwrap();
    assert!(manifest.engine.packages.enabled.is_empty());
    assert!(!project_path.join("assets/scripts").exists());
    assert!(!project_path.join("assets/rendering").exists());
    let world = std::fs::read_to_string(project_path.join("assets/worlds/main.acacia")).unwrap();
    assert!(!world.contains("[node.components.Camera"));
}

#[test]
fn package_driven_empty_scaffold_extends_the_core_sample() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("package-driven-core");

    create_project_with_packages(
        &project_path,
        "package-driven-core",
        PackageScaffoldOptions {
            engine_packages: Vec::new(),
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    let manifest = crate::manifest::ProjectManifest::load(&project_path).unwrap();
    assert!(
        manifest.engine.packages.enabled.is_empty(),
        "core template must not seed optional project packages"
    );
    let packages = manifest.resolve_engine_packages().unwrap();
    assert!(packages.contains("acacia-core"));
    assert!(!packages.contains("acacia-editor"));
    assert!(!packages.contains("acacia-rendering"));
    assert!(!packages.contains("acacia-platform-build"));

    let world = std::fs::read_to_string(project_path.join("assets/worlds/main.acacia")).unwrap();
    assert!(world.contains("name = \"Root\""));
    assert!(!world.contains("[node.components.Camera"));
    assert!(!world.contains("[node.components.DirectionalLight3D]"));

    let registry_toml = project_registry_toml(&project_path);
    let registry: toml::Table = toml::from_str(&registry_toml).unwrap();
    assert_eq!(
        registry.get("schema").and_then(toml::Value::as_integer),
        Some(i64::from(acacia_asset::REGISTRY_SCHEMA))
    );
    let assets = registry["assets"].as_array().unwrap();
    assert_eq!(assets.len(), 1);
    assert_eq!(
        assets[0]["path"].as_str(),
        Some("assets/worlds/main.acacia")
    );
    assert_eq!(
        world,
        std::fs::read_to_string(
            sample_project_path("core")
                .unwrap()
                .join("assets/worlds/main.acacia")
        )
        .unwrap(),
        "package selection must preserve the canonical core world"
    );
    assert!(!project_path.join("assets/materials").exists());
    assert!(!project_path.join("assets/rendering").exists());
    assert!(!project_path.join("assets/scripts").exists());
    assert!(!project_path
        .join("settings/project/render_pipeline.acaciadata")
        .exists());
    assert!(!project_path
        .join("settings/project/input.acaciadata")
        .exists());
    assert!(!project_path
        .join("settings/project/audio_mixer.acaciadata")
        .exists());
    assert!(!project_path
        .join("settings/project/physics.acaciadata")
        .exists());
    assert!(!project_path
        .join("settings/project/physics2d.acaciadata")
        .exists());
    assert!(!project_path
        .join("settings/project/terrain.acaciadata")
        .exists());
}

#[test]
fn package_driven_scaffold_writes_selected_packages_and_camera2d_world() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("package-driven-2d");
    let engine_packages = vec![
        "acacia-input".to_string(),
        "acacia-rendering2d".to_string(),
        "acacia-ui".to_string(),
        "acacia-tweening".to_string(),
        "acacia-cameras".to_string(),
        "acacia-platform-macos".to_string(),
    ];

    create_project_with_packages(
        &project_path,
        "package-driven-2d",
        PackageScaffoldOptions {
            engine_packages: engine_packages.clone(),
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    let manifest = crate::manifest::ProjectManifest::load(&project_path).unwrap();
    let world = std::fs::read_to_string(project_path.join("assets/worlds/main.acacia")).unwrap();

    assert_eq!(manifest.engine.packages.enabled, engine_packages);
    assert!(world.contains("[node.components.Camera2D]"));
    assert!(world.contains("[node.transform_2d]"));
    assert_eq!(
        world,
        std::fs::read_to_string(
            sample_project_path("2d-minimal")
                .unwrap()
                .join("assets/worlds/main.acacia")
        )
        .unwrap(),
        "package selection must preserve the canonical 2D world"
    );
}

#[test]
fn package_driven_scaffold_uses_transitive_renderer_sample() {
    let dir = tempfile::tempdir().unwrap();

    for (package, sample_id) in [
        ("acacia-lighting2d", "2d-minimal"),
        ("acacia-particles3d", "3d-minimal"),
    ] {
        let project_path = dir.path().join(package);
        create_project_with_packages(
            &project_path,
            package,
            PackageScaffoldOptions {
                engine_packages: vec![package.to_string()],
                skip_git_init: true,
                ..Default::default()
            },
        )
        .unwrap();

        assert_eq!(
            std::fs::read_to_string(project_path.join("assets/worlds/main.acacia")).unwrap(),
            std::fs::read_to_string(
                sample_project_path(sample_id)
                    .unwrap()
                    .join("assets/worlds/main.acacia")
            )
            .unwrap(),
            "{package} must select the canonical {sample_id} world through its resolved renderer",
        );
    }
}

#[test]
fn package_driven_scaffold_writes_managed_package_defines() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("package-defines");
    let engine_dll = dir.path().join("Acacia.Engine.dll");
    let generator_dll = dir.path().join("Acacia.SourceGenerator.dll");
    std::fs::write(&engine_dll, b"engine").unwrap();
    std::fs::write(&generator_dll, b"generator").unwrap();
    let paths = EnginePaths {
        engine_dll,
        source_generator_dll: Some(generator_dll),
        weaver_dll: None,
    };

    create_project_with_packages(
        &project_path,
        "package-defines",
        PackageScaffoldOptions {
            engine_packages: vec![
                "acacia-input".to_string(),
                "acacia-rendering2d".to_string(),
                "acacia-rendering3d".to_string(),
                "acacia-script-cs".to_string(),
                "acacia-ui".to_string(),
            ],
            engine_paths: Some(&paths),
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    let global_json_path = project_path.join("global.json");
    let generated_pin = std::fs::read(&global_json_path).unwrap();
    write_dotnet_global_json(&project_path).unwrap();
    assert_eq!(
        std::fs::read(global_json_path).unwrap(),
        generated_pin,
        "the generated managed SDK pin must be semantically accepted without replacement"
    );
    let content = std::fs::read_to_string(project_path.join("Directory.Build.props")).unwrap();
    assert!(content.contains("<AcaciaEnginePackageDefines>"));
    assert!(content.contains("ACACIA_ENGINE_PACKAGE_ACACIA_INPUT"));
    assert!(content.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING"));
    assert!(content.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D"));
    assert!(content.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D"));
    assert!(content.contains("ACACIA_ENGINE_PACKAGE_ACACIA_SCRIPT_CS"));
    assert!(content.contains("ACACIA_ENGINE_PACKAGE_ACACIA_UI"));
    assert!(content.contains(
        "<DefineConstants>$(DefineConstants);$(AcaciaEnginePackageDefines)</DefineConstants>"
    ));
}

#[test]
fn package_driven_scaffold_rejects_required_package_selection() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("package-driven-reject");

    let err = create_project_with_packages(
        &project_path,
        "package-driven-reject",
        PackageScaffoldOptions {
            engine_packages: vec!["acacia-core".to_string()],
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap_err();

    assert!(matches!(err, ProjectError::EnginePackages(_)));
}

#[test]
fn skip_git_init_does_not_create_git_dir() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("no-git");

    create_project(
        &project_path,
        "no-git",
        ScaffoldOptions {
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    assert!(
        !project_path.join(".git").exists(),
        "skip_git_init must prevent .git/ creation"
    );
}

#[test]
fn default_template_writes_3d_engine_packages_without_plugins_section() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("default-tmpl");

    create_project(
        &project_path,
        "default-tmpl",
        ScaffoldOptions {
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    let manifest = std::fs::read_to_string(project_path.join("acacia.toml")).unwrap();
    assert!(
        !manifest.contains("[plugins]"),
        "default manifest must not write removed [plugins] section"
    );
    assert!(
        manifest.contains("[engine.packages]"),
        "default manifest must write [engine.packages]"
    );
    assert!(
        manifest.contains("\"acacia-rendering3d\""),
        "default manifest must opt into acacia-rendering3d"
    );

    let parsed = crate::manifest::ProjectManifest::load(&project_path).unwrap();
    assert_eq!(
        parsed.engine.packages.enabled,
        vec!["acacia-rendering3d"],
        "3D minimal must declare only its direct renderer package"
    );
    let packages = parsed.resolve_engine_packages().unwrap();
    assert!(packages.contains("acacia-rendering"));
    assert!(packages.contains("acacia-rendering3d"));
    assert!(!packages.contains("acacia-rendering2d"));
}

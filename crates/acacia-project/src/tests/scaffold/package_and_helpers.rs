#[test]
fn package_driven_scaffold_with_no_rendering_packages_uses_core_world() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("package-driven-empty");

    create_project_with_packages(
        &project_path,
        "package-driven-empty",
        PackageScaffoldOptions {
            engine_packages: vec!["acacia-persistence".to_string()],
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    let world = std::fs::read_to_string(project_path.join("assets/worlds/main.acacia")).unwrap();
    assert_eq!(
        world,
        std::fs::read_to_string(
            sample_project_path("core")
                .unwrap()
                .join("assets/worlds/main.acacia")
        )
        .unwrap(),
        "non-rendering packages must preserve the canonical core world",
    );
}

#[test]
fn package_driven_scaffold_with_render3d_packages_writes_camera3d_world() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("package-driven-3d");

    create_project_with_packages(
        &project_path,
        "package-driven-3d",
        PackageScaffoldOptions {
            engine_packages: vec!["acacia-rendering3d".to_string()],
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    let world = std::fs::read_to_string(project_path.join("assets/worlds/main.acacia")).unwrap();
    assert!(world.contains("[node.components.Camera3D]"));
    assert!(world.contains("[node.components.DirectionalLight3D]"));
    assert!(!project_path.join("assets/scripts/csharp").exists());
    let manifest = std::fs::read_to_string(project_path.join("acacia.toml")).unwrap();
    assert!(!manifest.contains("[scripting]"));
}

#[test]
fn scaffold_options_default_uses_3d_minimal() {
    let dir = tempfile::tempdir().unwrap();
    let default_path = dir.path().join("no-template-id");
    let explicit_path = dir.path().join("explicit-3d");

    create_project(
        &default_path,
        "no-template-id",
        ScaffoldOptions {
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();
    create_project(
        &explicit_path,
        "explicit-3d",
        ScaffoldOptions {
            template_id: "3d-minimal".to_string(),
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    let default_manifest = crate::manifest::ProjectManifest::load(&default_path).unwrap();
    let explicit_manifest = crate::manifest::ProjectManifest::load(&explicit_path).unwrap();
    assert_eq!(
        default_manifest.engine.packages.enabled, explicit_manifest.engine.packages.enabled,
        "ScaffoldOptions::default must use the catalog's 3d-minimal template"
    );

    let default_world =
        std::fs::read_to_string(default_path.join("assets/worlds/main.acacia")).unwrap();
    let explicit_world =
        std::fs::read_to_string(explicit_path.join("assets/worlds/main.acacia")).unwrap();
    assert!(default_world.contains("[node.components.Camera3D]"));
    assert!(explicit_world.contains("[node.components.Camera3D]"));
}

#[test]
fn create_project_rejects_an_unknown_template_id() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("unknown-template");

    let err = create_project(
        &project_path,
        "unknown-template",
        ScaffoldOptions {
            template_id: "does-not-exist".to_string(),
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap_err();

    let message = err.to_string();
    assert!(
        message.contains("does-not-exist"),
        "error must name the unknown template: {message}"
    );
    for template_id in [
        "core",
        "2d-minimal",
        "3d-minimal",
        "rust-minimal",
        "nostd-minimal",
    ] {
        assert!(
            message.contains(template_id),
            "error must list canonical template '{template_id}': {message}"
        );
    }
}

#[test]
fn gitignore_excludes_cache_and_build_and_directory_build_props() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("ignore-test");

    create_project(&project_path, "ignore-test", ScaffoldOptions::default()).unwrap();

    let content = std::fs::read_to_string(project_path.join(".gitignore")).unwrap();
    assert!(content.contains("caches/"));
    assert!(content.contains("builds/"));
    assert!(content.contains("Directory.Build.props"));
}

#[test]
fn ensure_csproj_creates_when_missing() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("ensure-csproj");
    std::fs::create_dir_all(&project_path).unwrap();

    let path = ensure_csproj(&project_path, "my-game").unwrap();
    assert!(path.exists());

    let content = std::fs::read_to_string(&path).unwrap();
    assert!(content.contains("<RootNamespace>MyGame</RootNamespace>"));

    // SampleBehaviour.cs should also be created
    assert!(project_path
        .join("assets/scripts/csharp/SampleBehaviour.cs")
        .exists());
    assert_eq!(
        std::fs::read(project_path.join("global.json")).unwrap(),
        include_bytes!("../../../../../global.json")
    );
}

#[test]
fn ensure_csproj_noop_when_exists() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("ensure-noop");
    let scripts_dir = project_path.join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts_dir).unwrap();

    let csproj_path = scripts_dir.join("MyGame.csproj");
    std::fs::write(&csproj_path, "<Project>custom</Project>").unwrap();

    let path = ensure_csproj(&project_path, "my-game").unwrap();
    assert_eq!(path, csproj_path);

    let content = std::fs::read_to_string(&path).unwrap();
    assert_eq!(content, "<Project>custom</Project>");
}

#[test]
fn exact_dotnet_global_json_is_accepted_without_replacement() {
    for expected in [
        include_bytes!("../../../../../global.json").as_slice(),
        b"{\r\n  \"sdk\" : {\r\n    \"allowPrerelease\" : false,\r\n    \"rollForward\" : \"disable\",\r\n    \"version\" : \"10.0.400\"\r\n  }\r\n}\r\n".as_slice(),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("global.json");
        std::fs::write(&path, expected).unwrap();

        write_dotnet_global_json(dir.path()).unwrap();

        assert_eq!(std::fs::read(path).unwrap(), expected);
    }
}

#[test]
fn mismatched_dotnet_global_json_is_rejected_and_preserved() {
    let cases = [
        (
            "missing policy",
            r#"{"sdk":{"version":"user-selected"}}"#,
        ),
        (
            "conflicting version",
            r#"{"sdk":{"version":"10.0.301","rollForward":"disable","allowPrerelease":false}}"#,
        ),
        (
            "conflicting roll-forward policy",
            r#"{"sdk":{"version":"10.0.400","rollForward":"latestPatch","allowPrerelease":false}}"#,
        ),
        (
            "conflicting prerelease policy",
            r#"{"sdk":{"version":"10.0.400","rollForward":"disable","allowPrerelease":true}}"#,
        ),
        (
            "extra SDK policy",
            r#"{"sdk":{"version":"10.0.400","rollForward":"disable","allowPrerelease":false,"paths":[]}}"#,
        ),
        (
            "extra root policy",
            r#"{"sdk":{"version":"10.0.400","rollForward":"disable","allowPrerelease":false},"msbuild-sdks":{}}"#,
        ),
    ];

    for (case, custom) in cases {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("global.json");
        std::fs::write(&path, custom).unwrap();

        let error = write_dotnet_global_json(dir.path()).expect_err(case);

        assert_eq!(std::fs::read_to_string(&path).unwrap(), custom, "{case}");
        let message = error.to_string();
        assert!(message.contains("10.0.400"), "{case}");
        assert!(message.contains("\"rollForward\": \"disable\""), "{case}");
    }
}

#[test]
fn ensure_sln_creates_when_missing() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("ensure-sln");
    std::fs::create_dir_all(&project_path).unwrap();

    let path = ensure_sln(&project_path, "my-game").unwrap();
    assert!(path.exists());
    assert_eq!(path.file_name().unwrap(), "MyGame.sln");

    let content = std::fs::read_to_string(&path).unwrap();
    assert!(content.contains("MyGame.csproj"));
}

#[test]
fn ensure_sln_finds_existing() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("ensure-sln-exists");
    std::fs::create_dir_all(&project_path).unwrap();

    let existing = project_path.join("Custom.sln");
    std::fs::write(&existing, "existing sln").unwrap();

    let path = ensure_sln(&project_path, "my-game").unwrap();
    assert_eq!(path, existing);

    let content = std::fs::read_to_string(&path).unwrap();
    assert_eq!(content, "existing sln");
}

#[test]
fn csharp_project_namespace_sanitizes_identifiers() {
    // A digit-leading name is a legal project but an illegal C# namespace, so it
    // gains an underscore prefix instead of producing `namespace 3dMinimal`.
    assert_eq!(csharp_project_namespace("3d-minimal"), "_3dMinimal");
    // A normal kebab name pascal-cases through unchanged.
    assert_eq!(csharp_project_namespace("my-game"), "MyGame");
    assert_eq!(csharp_project_namespace("audio-bus-test"), "AudioBusTest");
    // Empty / all-separator input still yields a valid (minimal) identifier.
    assert_eq!(csharp_project_namespace(""), "_");
    assert_eq!(csharp_project_namespace("---"), "_");
    // A name that reduces to a bare underscore stays a valid identifier.
    assert_eq!(csharp_project_namespace("_"), "_");

    // Whatever the input, the first character is always a legal identifier start.
    for name in ["3d-minimal", "", "9lives", "_", "1a-2b", "über"] {
        let namespace = csharp_project_namespace(name);
        let first = namespace
            .chars()
            .next()
            .expect("derived namespace must be non-empty");
        assert!(
            first == '_' || first.is_ascii_alphabetic(),
            "namespace {namespace:?} for {name:?} must start with a letter or underscore"
        );
    }
}

#[test]
fn ensure_csproj_sanitizes_digit_leading_project_name() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("digit-leading");
    std::fs::create_dir_all(&project_path).unwrap();

    let path = ensure_csproj(&project_path, "3d-minimal").unwrap();
    assert_eq!(path.file_name().unwrap(), "_3dMinimal.csproj");

    let csproj = std::fs::read_to_string(&path).unwrap();
    assert!(
        csproj.contains("<RootNamespace>_3dMinimal</RootNamespace>"),
        "digit-leading name must produce a valid C# RootNamespace: {csproj}"
    );

    let cs =
        std::fs::read_to_string(project_path.join("assets/scripts/csharp/SampleBehaviour.cs")).unwrap();
    assert!(
        cs.contains("namespace _3dMinimal.Scripts;"),
        "generated namespace must be a valid C# identifier: {cs}"
    );
}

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
            sample_project_path("sample-core")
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
    let manifest = std::fs::read_to_string(crate::manifest::find_project_manifest(&project_path).unwrap()).unwrap();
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
            template_id: "sample-3d-minimal".to_string(),
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    let default_manifest = crate::manifest::ProjectManifest::load(&default_path).unwrap();
    let explicit_manifest = crate::manifest::ProjectManifest::load(&explicit_path).unwrap();
    assert_eq!(
        default_manifest.engine.packages.enabled, explicit_manifest.engine.packages.enabled,
        "ScaffoldOptions::default must use the catalog's sample-3d-minimal template"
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

    assert!(
        matches!(&err, ProjectError::UnknownTemplate { id } if id == "does-not-exist"),
        "{err}"
    );
    let message = err.to_string();
    for template_id in [
        "sample-core",
        "sample-2d-minimal",
        "sample-3d-minimal",
        "sample-rust-minimal",
        "sample-nostd-minimal",
    ] {
        assert!(
            message.contains(template_id),
            "error must list canonical template '{template_id}': {message}"
        );
    }
}

#[test]
fn gitignore_excludes_cache_and_build() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("ignore-test");

    create_project(&project_path, "ignore-test", ScaffoldOptions::default()).unwrap();

    let content = std::fs::read_to_string(project_path.join(".gitignore")).unwrap();
    assert!(content.contains("caches/"));
    assert!(content.contains("builds/"));
    assert!(!content.contains("Directory.Build.props"));
}

#[test]
fn ensure_csproj_creates_when_missing() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("ensure-csproj");
    std::fs::create_dir_all(&project_path).unwrap();

    let path = ensure_csproj(&project_path, "my-game").unwrap();
    assert!(path.exists());

    let content = std::fs::read_to_string(&path).unwrap();
    assert!(content.starts_with("<Project Sdk=\"Acacia.Sdk\">"));
    assert!(content.contains("<RootNamespace>MyGame</RootNamespace>"));

    // SampleBehaviour.cs should also be created
    assert!(project_path
        .join("assets/scripts/csharp/SampleBehaviour.cs")
        .exists());
    assert_eq!(
        std::fs::read_to_string(project_path.join("global.json")).unwrap(),
        pinned_project_global_json()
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
    let pinned = pinned_project_global_json();
    let reformatted = format!(
        "{{\r\n  \"msbuild-sdks\" : {{\r\n    \"Acacia.Sdk\" : \"{}\"\r\n  }},\r\n  \
         \"sdk\" : {{\r\n    \"allowPrerelease\" : false,\r\n    \"rollForward\" : \"disable\",\r\n    \
         \"version\" : \"10.0.405\"\r\n  }}\r\n}}\r\n",
        acacia_engine_identity::ENGINE_VERSION
    );
    for expected in [pinned.as_bytes(), reformatted.as_bytes()] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("global.json");
        std::fs::write(&path, expected).unwrap();
        let written_long_ago = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(written_long_ago)
            .unwrap();

        write_dotnet_global_json(dir.path()).unwrap();

        assert_eq!(std::fs::read(&path).unwrap(), expected);
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            written_long_ago,
            "a current pin must not be rewritten"
        );
    }
}

/// A pin another engine scaffolded: Acacia's shape and policy, `version`.
fn engine_dotnet_sdk_pin(version: &str) -> String {
    format!(
        r#"{{"sdk":{{"version":"{version}","rollForward":"disable","allowPrerelease":false}},"msbuild-sdks":{{"Acacia.Sdk":"{}"}}}}"#,
        acacia_engine_identity::ENGINE_VERSION
    )
}

fn global_json_dir_entries(dir: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

/// An older engine's pin is a mismatch like any other: it is refused, left as
/// it is, and the error names the SDK this engine expects.
#[test]
fn older_engine_dotnet_sdk_pin_is_rejected_and_preserved() {
    // 9.0.900 is older by number though newer by text.
    for older in ["10.0.400", "9.0.900"] {
        assert_dotnet_global_json_rejected_and_preserved(older, &engine_dotnet_sdk_pin(older));
    }
}

#[test]
fn newer_engine_dotnet_sdk_pin_is_rejected_and_preserved() {
    for newer in ["10.0.999", "99.0.100"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("global.json");
        let pin = engine_dotnet_sdk_pin(newer);
        std::fs::write(&path, &pin).unwrap();

        let error = write_dotnet_global_json(dir.path()).expect_err(newer);

        assert_eq!(std::fs::read_to_string(&path).unwrap(), pin, "{newer}");
        assert_eq!(global_json_dir_entries(dir.path()), ["global.json"]);
        assert!(
            matches!(
                &error,
                ProjectError::NewerDotnetSdkPin {
                    path: err_path,
                    project,
                    pinned,
                } if *err_path == path && project == newer && pinned == "10.0.405"
            ),
            "{error}"
        );
    }
}

#[test]
fn older_engine_dotnet_sdk_pin_with_an_extra_key_is_rejected_and_preserved() {
    for (case, custom) in [
        (
            "extra SDK key",
            r#"{"sdk":{"version":"10.0.400","rollForward":"disable","allowPrerelease":false,"paths":[]}}"#,
        ),
        (
            "extra root key",
            r#"{"sdk":{"version":"10.0.400","rollForward":"disable","allowPrerelease":false},"msbuild-sdks":{}}"#,
        ),
    ] {
        assert_dotnet_global_json_rejected_and_preserved(case, custom);
    }
}

#[test]
fn older_dotnet_sdk_pin_with_another_policy_is_rejected_and_preserved() {
    for (case, custom) in [
        (
            "roll-forward policy",
            r#"{"sdk":{"version":"10.0.400","rollForward":"latestPatch","allowPrerelease":false}}"#,
        ),
        (
            "prerelease policy",
            r#"{"sdk":{"version":"10.0.400","rollForward":"disable","allowPrerelease":true}}"#,
        ),
    ] {
        assert_dotnet_global_json_rejected_and_preserved(case, custom);
    }
}

fn assert_dotnet_global_json_rejected_and_preserved(case: &str, custom: &str) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("global.json");
    std::fs::write(&path, custom).unwrap();

    let error = write_dotnet_global_json(dir.path()).expect_err(case);

    assert_eq!(std::fs::read_to_string(&path).unwrap(), custom, "{case}");
    assert!(
        matches!(
            &error,
            ProjectError::ForeignDotnetSdkPin {
                path: err_path,
                expected,
            } if *err_path == path
                && expected.contains("10.0.405")
                && expected.contains("\"rollForward\": \"disable\"")
        ),
        "{case}: {error}"
    );
}

#[test]
fn mismatched_dotnet_global_json_is_rejected_and_preserved() {
    let cases = [
        (
            "missing policy",
            r#"{"sdk":{"version":"user-selected"}}"#,
        ),
        (
            "conflicting roll-forward policy",
            r#"{"sdk":{"version":"10.0.405","rollForward":"latestPatch","allowPrerelease":false}}"#,
        ),
        (
            "conflicting prerelease policy",
            r#"{"sdk":{"version":"10.0.405","rollForward":"disable","allowPrerelease":true}}"#,
        ),
        (
            "extra SDK policy",
            r#"{"sdk":{"version":"10.0.405","rollForward":"disable","allowPrerelease":false,"paths":[]}}"#,
        ),
        (
            "extra root policy",
            r#"{"sdk":{"version":"10.0.405","rollForward":"disable","allowPrerelease":false},"msbuild-sdks":{}}"#,
        ),
    ];

    for (case, custom) in cases {
        assert_dotnet_global_json_rejected_and_preserved(case, custom);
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
    // gains a letter prefix to keep the derived name in PascalCase.
    assert_eq!(csharp_project_namespace("3d-game"), "Project3dGame");
    // A normal kebab name pascal-cases through unchanged.
    assert_eq!(csharp_project_namespace("my-game"), "MyGame");
    assert_eq!(csharp_project_namespace("audio-bus-test"), "AudioBusTest");
    // Empty / all-separator input still yields a valid (minimal) identifier.
    assert_eq!(csharp_project_namespace(""), "Project");
    assert_eq!(csharp_project_namespace("---"), "Project");
    assert_eq!(csharp_project_namespace("_"), "Project");

    // Whatever the input, the first character is always a legal identifier start.
    for name in ["3d-game", "", "9lives", "_", "1a-2b", "über"] {
        let namespace = csharp_project_namespace(name);
        let first = namespace
            .chars()
            .next()
            .expect("derived namespace must be non-empty");
        assert!(
            first.is_ascii_alphabetic(),
            "namespace {namespace:?} for {name:?} must start with a letter"
        );
    }
}

#[test]
fn ensure_csproj_sanitizes_digit_leading_project_name() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("digit-leading");
    std::fs::create_dir_all(&project_path).unwrap();

    let path = ensure_csproj(&project_path, "3d-game").unwrap();
    assert_eq!(path.file_name().unwrap(), "Project3dGame.csproj");

    let csproj = std::fs::read_to_string(&path).unwrap();
    assert!(
        csproj.contains("<RootNamespace>Project3dGame</RootNamespace>"),
        "digit-leading name must produce a valid C# RootNamespace: {csproj}"
    );

    let cs =
        std::fs::read_to_string(project_path.join("assets/scripts/csharp/SampleBehaviour.cs")).unwrap();
    assert!(
        cs.contains("namespace Project3dGame.Scripts;"),
        "generated namespace must be a valid C# identifier: {cs}"
    );
}

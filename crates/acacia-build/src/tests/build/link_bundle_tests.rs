#[test]
fn step5_link_android_stages_native_library() {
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

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Release,
        TargetPlatform::Android,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let runtime_dir = ctx.paths.product_dir().join("runtime");
    let scripts_dir = ctx.paths.product_dir().join("scripts-native");
    std::fs::create_dir_all(&runtime_dir).unwrap();
    std::fs::create_dir_all(&scripts_dir).unwrap();
    std::fs::create_dir_all(ctx.paths.product_dir().join("data")).unwrap();
    std::fs::write(runtime_dir.join("libacacia_runtime.so"), "fake-runtime").unwrap();
    std::fs::write(ctx.paths.product_dir().join("data/catalog.bin"), "fake-catalog").unwrap();
    std::fs::write(scripts_dir.join("field_map.bin"), "fake-field-map").unwrap();
    std::fs::write(
        scripts_dir.join("behavior_manifest.json"),
        "fake-behavior-manifest",
    )
    .unwrap();

    let linked_dir = step_link(&ctx, &runtime_dir, &scripts_dir, None).unwrap();
    assert!(linked_dir.join("libacacia_runtime.so").exists());
    assert!(linked_dir.join("data/catalog.bin").exists());
    assert!(linked_dir.join("scripts/field_map.bin").exists());
    assert!(linked_dir.join("scripts/behavior_manifest.json").exists());
    assert!(!linked_dir.join("field_map.bin").exists());
    assert!(!linked_dir.join("behavior_manifest.json").exists());
}

#[test]
fn step5_link_server_stages_distinct_executable() {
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

    let ctx = BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Linux, RuntimeRole::Server, None)
        .unwrap();
    let runtime_dir = ctx.paths.product_dir().join("runtime");
    let scripts_dir = ctx.paths.product_dir().join("scripts-native");
    std::fs::create_dir_all(&runtime_dir).unwrap();
    std::fs::create_dir_all(&scripts_dir).unwrap();
    std::fs::write(runtime_dir.join("acacia-runtime"), "fake-runtime").unwrap();

    let linked_dir = step_link(&ctx, &runtime_dir, &scripts_dir, None).unwrap();
    assert!(linked_dir.join("testServer").exists());
    assert!(!linked_dir.join("test").exists());
    assert_eq!(
        ctx.paths.linked_executable().unwrap(),
        linked_dir.join("testServer")
    );
}

#[test]
fn step13_link_no_std_desktop_writes_only_the_content_image() {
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

[build.host]
default = "shell"

[build.host.shell]
kind = "no-std"
"#,
    )
    .unwrap();
    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Release,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let runtime_dir = ctx.paths.product_dir().join("runtime");
    let scripts_dir = ctx.paths.product_dir().join("scripts-native");
    let data_dir = ctx.paths.product_dir().join("data");
    std::fs::create_dir_all(&runtime_dir).unwrap();
    std::fs::create_dir_all(&scripts_dir).unwrap();
    std::fs::create_dir_all(data_dir.join("worlds")).unwrap();
    std::fs::write(runtime_dir.join("acacia-runtime"), "fake-runtime").unwrap();
    std::fs::write(data_dir.join("runtime.bin"), "runtime-manifest").unwrap();
    std::fs::write(data_dir.join("worlds/main.bin"), "world").unwrap();
    std::fs::write(data_dir.join("catalog.bin"), "catalog").unwrap();
    std::fs::write(scripts_dir.join("GameAssembly.dll"), "managed").unwrap();

    let linked_dir = step_link(&ctx, &runtime_dir, &scripts_dir, None).unwrap();
    let mut linked_files = walk_files(&linked_dir, WalkOptions::default())
        .unwrap()
        .into_iter()
        .map(|path| {
            path.strip_prefix(&linked_dir)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect::<Vec<_>>();
    linked_files.sort();

    assert_eq!(linked_files, ["data/content.image", "test"]);
    assert!(acacia_loader::ContentImage::from_bytes(
        &std::fs::read(linked_dir.join("data/content.image")).unwrap()
    )
    .is_ok());
}

#[test]
fn step13_link_bare_stages_staticlib_header_linkcheck_and_image() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "bare-game"

[engine.packages]
enabled = []

[build.host]
default = "handheld"

[build.host.handheld]
kind = "no-std"
target = "aarch64-unknown-none"
"#,
    )
    .unwrap();
    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Release,
        TargetPlatform::Bare,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let runtime_dir = ctx.paths.product_dir().join("runtime");
    let scripts_dir = ctx.paths.product_dir().join("scripts-native");
    let data_dir = ctx.paths.product_dir().join("data");
    std::fs::create_dir_all(&runtime_dir).unwrap();
    std::fs::create_dir_all(&scripts_dir).unwrap();
    std::fs::create_dir_all(data_dir.join("worlds")).unwrap();
    std::fs::write(runtime_dir.join("libacacia_host.a"), "staticlib").unwrap();
    std::fs::write(runtime_dir.join("acacia-runtime-linkcheck"), "linkcheck").unwrap();
    std::fs::write(data_dir.join("worlds/main.bin"), "world").unwrap();
    std::fs::write(data_dir.join("runtime.bin"), "runtime-manifest").unwrap();
    std::fs::write(data_dir.join("catalog.bin"), "catalog").unwrap();

    let linked_dir = step_link(&ctx, &runtime_dir, &scripts_dir, None).unwrap();
    let mut linked_files = walk_files(&linked_dir, WalkOptions::default())
        .unwrap()
        .into_iter()
        .map(|path| {
            path.strip_prefix(&linked_dir)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect::<Vec<_>>();
    linked_files.sort();

    assert_eq!(
        linked_files,
        [
            "acacia-runtime-linkcheck",
            "acacia_host.h",
            "data/content.image",
            "libacacia_host.a",
        ]
    );
    assert_eq!(
        std::fs::read(linked_dir.join("acacia_host.h")).unwrap(),
        std::fs::read(acacia_paths::engine_source_root().join("crates/acacia-boot/include/acacia_host.h")).unwrap()
    );
    assert!(acacia_loader::ContentImage::from_bytes(
        &std::fs::read(linked_dir.join("data/content.image")).unwrap()
    )
    .is_ok());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_ne!(
            std::fs::metadata(linked_dir.join("acacia-runtime-linkcheck"))
                .unwrap()
                .permissions()
                .mode()
                & 0o111,
            0
        );
    }
}

#[test]
fn step5_link_failure_preserves_the_last_runnable_server() {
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
    let ctx = BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Linux, RuntimeRole::Server, None)
        .unwrap();
    let runtime_dir = ctx.paths.product_dir().join("runtime");
    let scripts_dir = ctx.paths.product_dir().join("scripts-native");
    std::fs::create_dir_all(&runtime_dir).unwrap();
    std::fs::create_dir_all(&scripts_dir).unwrap();
    let runtime = runtime_dir.join("acacia-runtime");
    std::fs::write(&runtime, "last-good-runtime").unwrap();
    let linked_dir = step_link(&ctx, &runtime_dir, &scripts_dir, None).unwrap();
    std::fs::remove_file(runtime).unwrap();

    assert!(step_link(&ctx, &runtime_dir, &scripts_dir, None).is_err());

    assert_eq!(
        std::fs::read_to_string(linked_dir.join("testServer")).unwrap(),
        "last-good-runtime"
    );
}

#[test]
fn step5_link_ios_stages_static_library() {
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

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Release,
        TargetPlatform::Ios,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let runtime_dir = ctx.paths.product_dir().join("runtime");
    let scripts_dir = ctx.paths.product_dir().join("scripts-native");
    std::fs::create_dir_all(&runtime_dir).unwrap();
    std::fs::create_dir_all(&scripts_dir).unwrap();
    std::fs::write(runtime_dir.join("libacacia_runtime.a"), "fake-runtime").unwrap();

    let linked_dir = step_link(&ctx, &runtime_dir, &scripts_dir, None).unwrap();
    assert!(linked_dir.join("libacacia_runtime.a").exists());
}

#[test]
fn prune_drops_source_generator_artifacts_and_keeps_entry_assembly() {
    let dir = tempfile::tempdir().unwrap();
    let scripts_dir = dir.path();

    // Files the source generator emits as part of its netstandard2.0
    // build (analyzer payload + a stray runtimeconfig from its
    // host project) — these must all be pruned.
    std::fs::write(scripts_dir.join("Acacia.SourceGenerator.dll"), "fake").unwrap();
    std::fs::write(scripts_dir.join("Acacia.SourceGenerator.pdb"), "fake").unwrap();
    std::fs::write(scripts_dir.join("Acacia.SourceGenerator.deps.json"), "fake").unwrap();
    std::fs::write(
        scripts_dir.join("Acacia.SourceGenerator.runtimeconfig.json"),
        "fake",
    )
    .unwrap();
    std::fs::write(
        scripts_dir.join("Acacia.SourceGenerator.runtimeconfig.dev.json"),
        "fake",
    )
    .unwrap();

    // Engine + game-assembly payload — kept.
    std::fs::write(scripts_dir.join("Acacia.Engine.dll"), "fake").unwrap();
    std::fs::write(scripts_dir.join("GameAssembly.dll"), "fake").unwrap();
    std::fs::write(scripts_dir.join("GameAssembly.runtimeconfig.json"), "fake").unwrap();
    std::fs::write(
        scripts_dir.join(acacia_scripting_core::DOTNET_HOSTFXR_MARKER_FILE),
        "/private/acacia/libhostfxr\n",
    )
    .unwrap();
    std::fs::write(scripts_dir.join("field_map.bin"), "field-map").unwrap();
    std::fs::write(
        scripts_dir.join("behavior_manifest.json"),
        "behavior-manifest",
    )
    .unwrap();
    for artifact in [
        "script_fields.rs",
        "data_manifest.json",
        "descriptor_manifest.json",
        "behavior_task_manifest.json",
        "zone_schema_manifest.json",
    ] {
        std::fs::write(scripts_dir.join(artifact), "build-only").unwrap();
    }
    // Unrelated assembly that happens to share the SourceGenerator
    // prefix without a trailing dot — must NOT be pruned.
    std::fs::write(
        scripts_dir.join("Acacia.SourceGeneratorRuntime.dll"),
        "fake",
    )
    .unwrap();

    for stem in ["Acacia.Engine", "CoreLibrary", "GameAssembly.Library"] {
        for suffix in [".runtimeconfig.json", ".runtimeconfig.dev.json", ".dll"] {
            std::fs::write(scripts_dir.join(format!("{stem}{suffix}")), "reference").unwrap();
        }
    }
    std::fs::write(
        scripts_dir.join("GameAssembly.runtimeconfig.dev.json"),
        "entry",
    )
    .unwrap();

    prune_non_runtime_script_artifacts(scripts_dir, Some("GameAssembly")).unwrap();

    for stem in ["Acacia.Engine", "CoreLibrary", "GameAssembly.Library"] {
        assert!(!scripts_dir
            .join(format!("{stem}.runtimeconfig.json"))
            .exists());
        assert!(!scripts_dir
            .join(format!("{stem}.runtimeconfig.dev.json"))
            .exists());
        assert!(scripts_dir.join(format!("{stem}.dll")).exists());
    }
    assert!(scripts_dir
        .join("GameAssembly.runtimeconfig.dev.json")
        .exists());

    assert!(!scripts_dir.join("Acacia.SourceGenerator.dll").exists());
    assert!(!scripts_dir.join("Acacia.SourceGenerator.pdb").exists());
    assert!(!scripts_dir
        .join("Acacia.SourceGenerator.deps.json")
        .exists());
    assert!(!scripts_dir
        .join("Acacia.SourceGenerator.runtimeconfig.json")
        .exists());
    assert!(!scripts_dir
        .join("Acacia.SourceGenerator.runtimeconfig.dev.json")
        .exists());

    assert!(scripts_dir.join("Acacia.Engine.dll").exists());
    assert!(scripts_dir.join("GameAssembly.dll").exists());
    assert!(scripts_dir.join("GameAssembly.runtimeconfig.json").exists());
    assert!(scripts_dir
        .join(acacia_scripting_core::DOTNET_HOSTFXR_MARKER_FILE)
        .exists());
    assert!(scripts_dir.join("field_map.bin").exists());
    assert!(scripts_dir.join("behavior_manifest.json").exists());
    assert!(!scripts_dir.join("script_fields.rs").exists());
    assert!(!scripts_dir.join("data_manifest.json").exists());
    assert!(!scripts_dir.join("descriptor_manifest.json").exists());
    assert!(!scripts_dir.join("behavior_task_manifest.json").exists());
    assert!(!scripts_dir.join("zone_schema_manifest.json").exists());
    assert!(scripts_dir
        .join("Acacia.SourceGeneratorRuntime.dll")
        .exists());
}

#[test]
fn prune_rejects_a_missing_entry_configuration() {
    let dir = tempfile::tempdir().unwrap();
    let reference = dir.path().join("CoreLibrary.runtimeconfig.json");
    std::fs::write(&reference, "reference").unwrap();

    let error = prune_non_runtime_script_artifacts(dir.path(), Some("GameAssembly")).unwrap_err();
    assert!(error
        .to_string()
        .contains("GameAssembly.runtimeconfig.json"));
    assert!(reference.exists());
}

#[test]
fn prune_rejects_an_unpaired_runtime_metadata_artifact() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("field_map.bin"), "field-map").unwrap();

    let error = prune_non_runtime_script_artifacts(dir.path(), None).unwrap_err();
    assert!(error
        .to_string()
        .contains("field_map.bin and behavior_manifest.json together"));
    assert!(dir.path().join("field_map.bin").exists());
}

#[test]
fn step6_bundle_macos_creates_app_bundle() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "my-game"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Release,
        TargetPlatform::MacOS,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let linked_dir = ctx.paths.product_dir().join("linked");
    std::fs::create_dir_all(&linked_dir).unwrap();
    std::fs::write(linked_dir.join("my-game"), "fake-executable").unwrap();

    let bundle_dir = step_bundle(&ctx, &linked_dir, None).unwrap();
    assert!(bundle_dir.exists());
    assert!(bundle_dir
        .join("my-game.app/Contents/MacOS/my-game")
        .exists());
    assert!(bundle_dir.join("my-game.app/Contents/Info.plist").exists());
}

#[test]
fn step6_bundle_goes_where_the_build_asks() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path().join("game");
    std::fs::create_dir(&project_dir).unwrap();
    let manifest = "[project]\nname = \"my-game\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n";
    std::fs::write(project_dir.join("acacia.toml"), manifest).unwrap();
    let mut ctx = BuildContext::new(
        &project_dir,
        BuildProfile::Release,
        TargetPlatform::MacOS,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    ctx.paths = ctx.paths.clone().with_bundle_dir(dir.path().join("apps.noindex"));
    let linked_dir = ctx.paths.product_dir().join("linked");
    std::fs::create_dir_all(&linked_dir).unwrap();
    std::fs::write(linked_dir.join("my-game"), "fake-executable").unwrap();

    let bundle_dir = step_bundle(&ctx, &linked_dir, None).unwrap();
    assert_eq!(bundle_dir, dir.path().join("apps.noindex"));
    assert!(bundle_dir.join("my-game.app/Contents/Info.plist").exists());
    assert!(!ctx.paths.product_dir().join("bundle").exists());
}

#[test]
fn step6_bundle_linux_creates_launch_script() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "my-game"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Release,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    std::fs::write(project_dir.join("Cargo.toml"), "[workspace]\n[profile.release]\nstrip = \"none\"\n").unwrap();
    let linked_dir = ctx.paths.product_dir().join("linked");
    std::fs::create_dir_all(&linked_dir).unwrap();
    std::fs::write(linked_dir.join("my-game"), "fake-executable").unwrap();

    let bundle_dir = step_bundle(&ctx, &linked_dir, None).unwrap();
    assert!(bundle_dir.join("my-game/my-game").exists());
    assert!(bundle_dir.join("my-game/launch.sh").exists());
}

#[test]
fn step6_bundle_linux_server_uses_distinct_product_name() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "my-game"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    let ctx =
        BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Linux, RuntimeRole::Server, None)
            .unwrap();
    std::fs::write(project_dir.join("Cargo.toml"), "[workspace]\n[profile.release]\nstrip = \"none\"\n").unwrap();
    let linked_dir = ctx.paths.product_dir().join("linked");
    std::fs::create_dir_all(&linked_dir).unwrap();
    std::fs::write(linked_dir.join("my-gameServer"), "fake-executable").unwrap();

    let bundle_dir = step_bundle(&ctx, &linked_dir, None).unwrap();
    assert!(bundle_dir.join("my-gameServer/my-gameServer").exists());
    assert!(bundle_dir.join("my-gameServer/launch.sh").exists());
    assert!(!bundle_dir.join("my-game").exists());
}

#[test]
fn step6_bundle_android_creates_gradle_project() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "my-game"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Release,
        TargetPlatform::Android,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let linked_dir = ctx.paths.product_dir().join("linked");
    std::fs::create_dir_all(&linked_dir).unwrap();
    std::fs::write(linked_dir.join("libacacia_runtime.so"), "fake-runtime").unwrap();

    let bundle_dir = step_bundle(&ctx, &linked_dir, None).unwrap();
    assert!(bundle_dir.join("my-game-android/settings.gradle").exists());
    assert!(bundle_dir
        .join("my-game-android/app/src/main/AndroidManifest.xml")
        .exists());
    assert!(bundle_dir
        .join("my-game-android/app/src/main/jniLibs/arm64-v8a/libacacia_runtime.so")
        .exists());
}

#[test]
fn step6_bundle_ios_creates_xcode_ready_project() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "my-game"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Release,
        TargetPlatform::Ios,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let linked_dir = ctx.paths.product_dir().join("linked");
    std::fs::create_dir_all(&linked_dir).unwrap();
    std::fs::write(linked_dir.join("libacacia_runtime.a"), "fake-runtime").unwrap();

    let bundle_dir = step_bundle(&ctx, &linked_dir, None).unwrap();
    assert!(bundle_dir
        .join("my-game-ios/Libraries/libacacia_runtime.a")
        .exists());
    assert!(bundle_dir.join("my-game-ios/Sources/main.m").exists());
    assert!(bundle_dir.join("my-game-ios/App/Info.plist").exists());
    assert!(bundle_dir
        .join("my-game-ios/my-game.xcodeproj/project.pbxproj")
        .exists());
}

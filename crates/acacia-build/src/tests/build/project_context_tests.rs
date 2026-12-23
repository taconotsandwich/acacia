#[test]
fn build_context_construction() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "test-game"

[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    // Feed back std's canonical spelling too: on Windows it has a verbatim
    // prefix, even when the original project path did not.
    let ctx = BuildContext::new(
        &project_dir.canonicalize().unwrap(),
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    // BuildContext canonicalizes the project dir up front, so all derived paths
    // hang off the canonical form rather than the raw (possibly symlinked) input.
    let canonical = dunce::canonicalize(project_dir).unwrap();
    assert_eq!(ctx.project_dir, canonical);
    assert_eq!(ctx.manifest.project.name, "test-game");
    assert_eq!(
        ctx.paths.product_dir(),
        canonical.join("builds/client/linux/dev")
    );
    assert_eq!(
        ctx.paths.cache_dir(),
        acacia_paths::project_cache_dir(&canonical).join("client/linux/dev")
    );
    assert_eq!(ctx.asset_dir, canonical.join("assets"));
    assert_eq!(
        ctx.host_kind(),
        acacia_project::manifest::BuildHostKind::Std
    );
    // The build compiles against the engine source this tool resolves, and
    // writes where builds of that source write: a checkout's `target`.
    assert_eq!(ctx.engine_source_root, acacia_paths::engine_source_root());
    assert_eq!(ctx.engine_output_root, ctx.engine_source_root.join("target"));
    assert_eq!(
        ctx.engine_identity,
        acacia_engine_identity::capture::from_source(&ctx.engine_source_root).unwrap()
    );
}

#[test]
fn build_context_for_bare_reads_the_selected_profile_triple() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("acacia.toml"),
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
        dir.path(),
        BuildProfile::Release,
        TargetPlatform::Bare,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    assert_eq!(ctx.rust_target(), "aarch64-unknown-none");
    assert_eq!(ctx.architecture(), "aarch64");
    assert_eq!(
        ctx.host_kind(),
        acacia_project::manifest::BuildHostKind::NoStd
    );
    assert_eq!(
        ctx.paths.product_dir(),
        dunce::canonicalize(dir.path())
            .unwrap()
            .join("builds/client/bare-handheld/release")
    );
    assert_eq!(ctx.import_target().unwrap().platform(), "bare");
    assert_eq!(ctx.paths.linked_executable(), None);
}

#[test]
fn build_context_rejects_bare_without_a_selected_profile() {
    let dir = tempfile::tempdir().unwrap();
    write_context_manifest(dir.path(), "[]");
    let error = BuildContext::new(dir.path(), BuildProfile::Release, TargetPlatform::Bare, RuntimeRole::Client, None)
        .err()
        .expect("bare without a host profile must fail");
    assert!(
        matches!(error, BuildError::BareProfileRequired),
        "unexpected error: {error:?}"
    );
}

#[test]
fn build_context_host_flag_overrides_the_manifest_default() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("acacia.toml"),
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

[build.host.sensor]
kind = "no-std"
target = "thumbv7em-none-eabihf"
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(
        dir.path(),
        BuildProfile::Release,
        TargetPlatform::Bare,
        RuntimeRole::Client,
        Some("sensor"),
    )
    .unwrap();
    assert_eq!(ctx.rust_target(), "thumbv7em-none-eabihf");
    assert_eq!(ctx.architecture(), "thumbv7em");
    assert!(ctx.paths.product_dir().ends_with("builds/client/bare-sensor/release"));
}

#[test]
fn server_build_context_isolated_from_client_output() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "test-game"

[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    let client = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let server =
        BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux, RuntimeRole::Server, None).unwrap();

    let canonical = dunce::canonicalize(project_dir).unwrap();
    let builds = acacia_paths::project_builds_dir(&canonical);
    assert_eq!(client.paths.product_dir(), builds.join("client/linux/dev"));
    assert_eq!(server.paths.product_dir(), builds.join("server/linux/dev"));
    assert_eq!(
        client.paths.cache_dir(),
        acacia_paths::project_cache_dir(&canonical).join("client/linux/dev")
    );
    assert_eq!(
        server.paths.cache_dir(),
        acacia_paths::project_cache_dir(&canonical).join("server/linux/dev")
    );
    assert_eq!(client.product_name(), "test-game");
    assert_eq!(server.product_name(), "test-gameServer");
    assert_eq!(
        server.paths.linked_executable().unwrap(),
        server.paths.product_dir().join("linked/test-gameServer")
    );
}

#[cfg(all(
    feature = "acacia-lighting2d",
    feature = "acacia-tilemap",
    feature = "acacia-timeline",
    feature = "acacia-physics2d",
    feature = "acacia-networking"
))]
#[test]
fn server_build_preserves_semantic_packages_and_selects_headless_features() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "network-game"

[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-lighting2d", "acacia-tilemap", "acacia-timeline", "acacia-physics2d", "acacia-networking"]
"#,
    )
    .unwrap();

    let client = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let server =
        BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux, RuntimeRole::Server, None).unwrap();

    assert!(client.engine_packages.contains("acacia-lighting2d"));
    assert!(client.engine_packages.contains("acacia-timeline"));
    assert_eq!(server.engine_packages, client.engine_packages);

    let features =
        runtime_cargo_features_for_build(&server.engine_packages, RuntimeRole::Server, TargetPlatform::Linux);
    assert!(features.iter().any(|i| i == "internal-server-tilemap"));
    assert!(features.iter().any(|i| i == "acacia-physics2d"));
    assert!(features.iter().any(|i| i == "acacia-animation3d"));
    assert!(features.iter().any(|i| i == "acacia-networking"));
    assert!(!features.iter().any(|i| i == "acacia-rendering"));
    assert!(!features.iter().any(|i| i == "acacia-rendering2d"));
    assert!(!features.iter().any(|i| i == "acacia-audio"));
    assert!(!features.iter().any(|i| i == "acacia-timeline"));

    let defines = acacia_engine_packages::managed_engine_package_defines(&server.engine_packages);
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_AUDIO"));

    let client_defines = managed_build_defines(Some(&client.runtime_packages), client.role.is_server());
    let server_defines = managed_build_defines(Some(&server.runtime_packages), server.role.is_server());
    assert!(!client_defines.contains("ACACIA_SERVER"));
    assert!(server_defines.contains("ACACIA_SERVER"));
    assert!(!defines.contains("ACACIA_SERVER"));
}

#[cfg(all(
    feature = "acacia-tilemap",
    feature = "acacia-video",
    feature = "acacia-physics2d"
))]
#[test]
fn build_context_resolves_the_runtime_packages_of_its_role() {
    let dir = tempfile::tempdir().unwrap();
    write_context_manifest(
        dir.path(),
        r#"["acacia-tilemap", "acacia-video", "acacia-physics2d", "acacia-http-server"]"#,
    );
    let client = BuildContext::new(
        dir.path(),
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let server =
        BuildContext::new(dir.path(), BuildProfile::Dev, TargetPlatform::Linux, RuntimeRole::Server, None).unwrap();

    assert_eq!(server.engine_packages, client.engine_packages);
    for ctx in [&client, &server] {
        let enabled_order: Vec<&String> = ctx
            .engine_packages
            .enabled()
            .iter()
            .filter(|package| ctx.runtime_packages.contains(package))
            .collect();
        assert_eq!(enabled_order, ctx.runtime_packages.iter().collect::<Vec<_>>());
    }

    // acacia-http has runtime features for neither role, so both keep it.
    for package in ["acacia-core", "acacia-tilemap", "acacia-physics", "acacia-physics2d", "acacia-http"] {
        assert!(client.runtime_includes(package), "client runtime should include {package}");
        assert!(server.runtime_includes(package), "server runtime should include {package}");
    }
    for package in [
        "acacia-input",
        "acacia-rendering",
        "acacia-window",
        "acacia-rendering2d",
        "acacia-ui",
        "acacia-audio",
        "acacia-video",
    ] {
        assert!(client.runtime_includes(package), "client runtime should include {package}");
        assert!(!server.runtime_includes(package), "server runtime should leave out {package}");
    }
    assert!(!client.runtime_includes("acacia-http-server"));
    assert!(server.runtime_includes("acacia-http-server"));
    for ctx in [&client, &server] {
        assert!(!ctx.runtime_includes("acacia-rendering3d"));
        assert!(!ctx.runtime_includes("acacia-unknown"));
    }
}

#[test]
fn server_build_rejects_non_desktop_targets_before_building() {
    let dir = tempfile::tempdir().unwrap();
    let error = cmd_build(
        dir.path(),
        BuildProfile::Dev,
        TargetPlatform::Web,
        RuntimeRole::Server,
    )
    .unwrap_err();

    assert!(
        matches!(
            error,
            BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::ServerBuildUnsupported { target }
                        if *target == "web"
                )
        ),
        "unexpected error: {error:?}"
    );
}

fn write_context_manifest(project_dir: &Path, enabled: &str) {
    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            "[project]\nname = \"platform-test\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = {enabled}\n"
        ),
    )
    .unwrap();
}

#[test]
fn build_context_adds_platform_only_for_an_unconfigured_native_host() {
    let Some(host) = TargetPlatform::detect_native_host() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    write_context_manifest(dir.path(), "[]");

    let client = BuildContext::new(dir.path(), BuildProfile::Dev, host, RuntimeRole::Client, None).unwrap();
    let server = BuildContext::new(dir.path(), BuildProfile::Dev, host, RuntimeRole::Server, None).unwrap();
    let host_package = acacia_engine_packages::host_platform_package_id();
    assert!(client.engine_packages.contains(host_package));
    assert!(client.engine_packages.contains("acacia-platform-build"));
    validate_platform_build_package(host, &client.engine_packages).unwrap();
    assert_eq!(server.engine_packages, client.engine_packages);
    assert!(client.manifest.engine.packages.enabled.is_empty());
}

#[test]
fn build_context_keeps_explicit_and_cross_platforms_strict() {
    let cross = tempfile::tempdir().unwrap();
    write_context_manifest(cross.path(), "[]");
    let cross = BuildContext::new(
        cross.path(),
        BuildProfile::Dev,
        TargetPlatform::Web,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    assert!(!cross.engine_packages.contains("acacia-platform-build"));
    assert!(validate_platform_build_package(TargetPlatform::Web, &cross.engine_packages).is_err());

    let Some(host) = TargetPlatform::detect_native_host() else {
        return;
    };
    for enabled in ["[\"acacia-platform-build\"]", "[\"acacia-platform-web\"]"] {
        let explicit = tempfile::tempdir().unwrap();
        write_context_manifest(explicit.path(), enabled);
        let explicit = BuildContext::new(explicit.path(), BuildProfile::Dev, host, RuntimeRole::Client, None).unwrap();
        assert!(
            !explicit
                .engine_packages
                .contains(acacia_engine_packages::host_platform_package_id())
        );
        assert!(validate_platform_build_package(host, &explicit.engine_packages).is_err());
    }
}

#[test]
fn platform_build_validation_requires_concrete_platform_package() {
    let packages =
        acacia_engine_packages::resolve_engine_packages(["acacia-platform-build"]).unwrap();
    let err = validate_platform_build_package(TargetPlatform::MacOS, &packages).unwrap_err();
    assert!(
        matches!(
            err,
            BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::TargetRequiresEnginePackage { target, package }
                        if *target == "macos" && *package == "acacia-platform-macos"
                )
        ),
        "unexpected error: {err:?}"
    );

    let packages =
        acacia_engine_packages::resolve_engine_packages(["acacia-platform-macos"]).unwrap();
    validate_platform_build_package(TargetPlatform::MacOS, &packages).unwrap();

    let err = validate_platform_build_package(TargetPlatform::Fedora, &packages).unwrap_err();
    assert!(
        matches!(
            err,
            BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::TargetRequiresEnginePackage { target, package }
                        if *target == "fedora" && *package == "acacia-platform-fedora"
                )
        ),
        "unexpected error: {err:?}"
    );

    let video_packages = acacia_engine_packages::resolve_engine_packages(["acacia-video"]).unwrap();
    let client_video = acacia_engine_packages::engine_packages_for_role(&video_packages, false);
    let server_video = acacia_engine_packages::engine_packages_for_role(&video_packages, true);
    let host = TargetPlatform::detect_native_host().unwrap();
    validate_engine_package_target_support(host, &client_video).unwrap();
    let err = validate_engine_package_target_support(TargetPlatform::Web, &client_video).unwrap_err();
    // The web refusal names the engine's own limit rather than the host's: the
    // decoder does not compile for wasm32, so no runner can be added to fix it.
    assert!(
        matches!(
            err,
            BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::VideoUnsupportedTarget { target, detail }
                        if *target == "web" && detail.contains("wasm32")
                )
        ),
        "unexpected error: {err:?}"
    );

    if host != TargetPlatform::MacOS {
        let err =
            validate_engine_package_target_support(TargetPlatform::MacOS, &client_video).unwrap_err();
        assert!(
            matches!(
                err,
                BuildError::Host(ref inner)
                    if matches!(
                        inner.as_ref(),
                        crate::error::HostBuildError::VideoUnsupportedTarget { target, detail }
                            if *target == "macos" && detail.contains("no non-native build is proven")
                    )
            ),
            "unexpected error: {err:?}"
        );
    }
    validate_engine_package_target_support(TargetPlatform::Web, &server_video).unwrap();

    if host == TargetPlatform::Linux {
        for alias in [
            TargetPlatform::SteamOS,
            TargetPlatform::Fedora,
            TargetPlatform::Ubuntu,
        ] {
            validate_engine_package_target_support(alias, &client_video).unwrap();
        }
    }
}

#[test]
fn server_build_selects_its_startup_world_without_changing_the_client() {
    let dir = tempfile::tempdir().unwrap();
    write_context_manifest(dir.path(), "[]");
    let path = dir.path().join("acacia.toml");
    let original = std::fs::read_to_string(&path).unwrap();
    std::fs::write(
        &path,
        format!(
            "{original}\n[build]\nstartup_world = \"assets/scenes/client.acacia\"\nserver_startup_world = \"assets/scenes/server.acacia\"\n"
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
    let server =
        BuildContext::new(dir.path(), BuildProfile::Dev, TargetPlatform::Linux, RuntimeRole::Server, None).unwrap();
    assert_eq!(
        client.manifest.build.startup_world.as_deref(),
        Some("assets/scenes/client.acacia")
    );
    assert_eq!(
        server.manifest.build.startup_world.as_deref(),
        Some("assets/scenes/server.acacia")
    );
    assert_eq!(
        acacia_project::manifest::ProjectManifest::load(dir.path())
            .unwrap()
            .build
            .startup_world
            .as_deref(),
        Some("assets/scenes/client.acacia")
    );
}

#[test]
fn server_build_rejects_a_startup_world_outside_the_project() {
    let dir = tempfile::tempdir().unwrap();
    write_context_manifest(dir.path(), "[]");
    let path = dir.path().join("acacia.toml");
    let original = std::fs::read_to_string(&path).unwrap();
    std::fs::write(
        &path,
        format!("{original}\n[build]\nserver_startup_world = \"../server.acacia\"\n"),
    )
    .unwrap();
    let error = BuildContext::new(dir.path(), BuildProfile::Dev, TargetPlatform::Linux, RuntimeRole::Server, None)
        .err()
        .expect("server startup must remain inside the project");
    assert!(
        matches!(
            error,
            BuildError::Assets(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::AssetBuildError::InvalidStartupWorld(
                        acacia_loader::StartupWorldError::OutsideProject { .. }
                    )
                )
        ),
        "unexpected error: {error:?}"
    );
    assert_eq!(
        error.to_string(),
        "invalid startup_world: '../server.acacia' must stay inside the project"
    );
}

#[test]
fn products_of_different_roles_targets_and_profiles_share_no_writable_directory() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"test-game\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let root = dunce::canonicalize(project.path()).unwrap();
    let builds = acacia_paths::project_builds_dir(&root);
    let caches = acacia_paths::project_cache_dir(&root);
    let context = |role, target, profile| BuildContext::new(&root, profile, target, role, None).unwrap();
    let paths = |role, target, profile| context(role, target, profile).paths;

    let web_release = paths(RuntimeRole::Client, TargetPlatform::Web, BuildProfile::Release);
    assert_eq!(web_release.product_dir(), builds.join("client/web/release"));
    assert_eq!(web_release.cache_dir(), caches.join("client/web/release"));
    let ios_simulator = paths(RuntimeRole::Client, TargetPlatform::IosSimulator, BuildProfile::Dev);
    assert_eq!(ios_simulator.product_dir(), builds.join("client/ios-sim/dev"));

    let mut tests = context(RuntimeRole::Client, TargetPlatform::Linux, BuildProfile::Dev);
    tests.use_test_host(crate::build::context::TestBuildHost::Player);
    assert_eq!(tests.paths.product_dir(), builds.join("tests/linux/dev"));
    assert_eq!(tests.paths.cache_dir(), caches.join("tests/linux/dev"));
    assert_eq!(
        web_release.wasm_bindgen_tool_dir("0.2.0"),
        caches.join("tools/wasm-bindgen/0.2.0"),
        "the downloaded tool is shared by every product"
    );
}

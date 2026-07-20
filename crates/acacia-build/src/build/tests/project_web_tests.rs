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

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    // BuildContext canonicalizes the project dir up front, so all derived paths
    // hang off the canonical form rather than the raw (possibly symlinked) input.
    let canonical = project_dir.canonicalize().unwrap();
    assert_eq!(ctx.manifest.project.name, "test-game");
    assert_eq!(
        ctx.build_dir,
        canonical.join("build/x86_64-unknown-linux-gnu/dev")
    );
    assert_eq!(ctx.cache_dir, canonical.join(".acacia-cache"));
    assert_eq!(ctx.asset_dir, canonical.join("assets"));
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

    let client = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let server =
        BuildContext::new_server(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();

    let canonical = project_dir.canonicalize().unwrap();
    assert_eq!(server.build_dir, client.build_dir.join("server"));
    assert_eq!(client.cache_dir, canonical.join(".acacia-cache"));
    assert_eq!(server.cache_dir, canonical.join(".acacia-cache/server"));
    assert_eq!(client.product_name(), "test-game");
    assert_eq!(server.product_name(), "test-gameServer");
    assert_eq!(
        server.linked_executable_path().unwrap(),
        server.build_dir.join("linked/test-gameServer")
    );
}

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
enabled = ["acacia-light2d", "acacia-timeline", "acacia-physics2d", "acacia-net"]
"#,
    )
    .unwrap();

    let client = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let server =
        BuildContext::new_server(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();

    assert!(client.engine_packages.contains("acacia-light2d"));
    assert!(client.engine_packages.contains("acacia-timeline"));
    assert_eq!(server.engine_packages, client.engine_packages);

    let features =
        runtime_cargo_features_for_build(&server.engine_packages, true, TargetPlatform::Linux);
    assert!(features.contains(&"internal-server-tilemap".to_string()));
    assert!(features.contains(&"acacia-physics2d".to_string()));
    assert!(features.contains(&"acacia-animation".to_string()));
    assert!(features.contains(&"acacia-net".to_string()));
    assert!(!features.contains(&"acacia-render".to_string()));
    assert!(!features.contains(&"acacia-render2d".to_string()));
    assert!(!features.contains(&"acacia-audio".to_string()));
    assert!(!features.contains(&"acacia-timeline".to_string()));

    let defines = acacia_engine_packages::managed_engine_package_defines(&server.engine_packages);
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_NET"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDER"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_AUDIO"));

    let client_defines = managed::managed_engine_package_defines(&client);
    let server_defines = managed::managed_engine_package_defines(&server);
    let server_tooling_defines = managed::managed_tooling_package_defines(&server);
    assert!(!client_defines.contains("ACACIA_SERVER"));
    assert!(server_defines.contains("ACACIA_SERVER"));
    assert!(!server_tooling_defines.contains("ACACIA_SERVER"));
}

#[test]
fn server_build_rejects_non_desktop_targets_before_building() {
    let dir = tempfile::tempdir().unwrap();
    let error = cmd_build(
        dir.path(),
        BuildProfile::Dev,
        TargetPlatform::Web,
        BuildRole::Server,
    )
    .unwrap_err();

    assert!(
        error
            .to_string()
            .contains("web' does not support dedicated server builds"),
        "unexpected error: {error}"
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

    let client = BuildContext::new(dir.path(), BuildProfile::Dev, host).unwrap();
    let server = BuildContext::new_server(dir.path(), BuildProfile::Dev, host).unwrap();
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
    let cross = BuildContext::new(cross.path(), BuildProfile::Dev, TargetPlatform::Web).unwrap();
    assert!(!cross.engine_packages.contains("acacia-platform-build"));
    assert!(validate_platform_build_package(TargetPlatform::Web, &cross.engine_packages).is_err());

    let Some(host) = TargetPlatform::detect_native_host() else {
        return;
    };
    for enabled in [
        "[\"acacia-platform-build\"]",
        "[\"acacia-platform-web\"]",
    ] {
        let explicit = tempfile::tempdir().unwrap();
        write_context_manifest(explicit.path(), enabled);
        let explicit = BuildContext::new(explicit.path(), BuildProfile::Dev, host).unwrap();
        assert!(!explicit
            .engine_packages
            .contains(acacia_engine_packages::host_platform_package_id()));
        assert!(validate_platform_build_package(host, &explicit.engine_packages).is_err());
    }
}

#[test]
fn platform_build_validation_requires_concrete_platform_package() {
    let packages =
        acacia_engine_packages::resolve_engine_packages(["acacia-platform-build"]).unwrap();
    let err = validate_platform_build_package(TargetPlatform::MacOS, &packages).unwrap_err();
    assert!(
        err.to_string().contains("acacia-platform-macos"),
        "unexpected error: {err}"
    );

    let packages =
        acacia_engine_packages::resolve_engine_packages(["acacia-platform-macos"]).unwrap();
    validate_platform_build_package(TargetPlatform::MacOS, &packages).unwrap();

    let err = validate_platform_build_package(TargetPlatform::Fedora, &packages).unwrap_err();
    assert!(
        err.to_string().contains("acacia-platform-fedora"),
        "unexpected error: {err}"
    );
}

#[test]
fn web_bundle_browser_policy_adopts_viewport() {
    let dir = tempfile::tempdir().unwrap();
    let config = PlayerConfig {
        web_canvas_resize_policy: WebCanvasResizePolicy::Browser,
        ..PlayerConfig::default()
    };

    write_web_bundle_files(dir.path(), "web-game", &config).unwrap();

    let html = std::fs::read_to_string(dir.path().join("index.html")).unwrap();
    let main = std::fs::read_to_string(dir.path().join("main.js")).unwrap();
    assert!(html.contains("width: 100%;"));
    assert!(html.contains("height: 100%;"));
    assert!(html.contains("viewport-fit=cover"));
    assert!(html.contains("interactive-widget=resizes-content"));
    assert!(html.contains("overscroll-behavior: none;"));
    assert!(html.contains("touch-action: none;"));
    assert!(html.contains(r#"<link rel="icon" href="data:,">"#));
    assert!(html.contains(r#"<canvas id="acacia-canvas" tabindex="0"></canvas>"#));
    assert!(html.contains(r#"<script type="module" src="./main.js?v="#));
    assert!(main.contains(r#"from "./pkg/acacia_runtime.js?v="#));
    assert!(main.contains(
        r#"init({ module_or_path: new URL(`./pkg/acacia_runtime_bg.wasm?v=${cacheToken}`, import.meta.url) })"#
    ));
    assert!(main.contains(
        r#"const dotnetBootConfigUrl = new URL("./scripts/dotnet.boot.js", import.meta.url).toString();"#
    ));
    assert!(main
        .contains(r#"const dotnetBootConfigProbeUrl = `${dotnetBootConfigUrl}?v=${cacheToken}`;"#));
    assert!(
        main.contains(r#"fetch(dotnetBootConfigProbeUrl, { method: "HEAD", cache: "no-store" })"#)
    );
    assert!(main.contains(r#".withConfigSrc(dotnetBootConfigUrl)"#));
    assert!(main.contains(r#"cache: "no-store""#));
    assert!(main.contains("installAcaciaErrorHandlers();"));
    assert!(main.contains("await ensureWebGpuAvailable();"));
    assert!(main.contains("const adapter = await gpu.requestAdapter();"));
    assert!(!main.contains("powerPreference"));
    assert!(main.contains("globalThis.__acaciaShowError = showAcaciaError;"));
    assert!(!main.contains("__acaciaManagedSyncToEcs"));
    assert!(!main.contains("__acaciaManagedSyncFromEcs"));
}

#[test]
fn managed_engine_package_defines_are_msbuild_safe() {
    assert_eq!(
        acacia_engine_packages::managed_engine_package_define("acacia-render2d"),
        "ACACIA_ENGINE_PACKAGE_ACACIA_RENDER2D"
    );
    assert_eq!(
        msbuild_property_arg(
            "AcaciaEnginePackageDefines",
            "ACACIA_ENGINE_PACKAGE_ACACIA_UI;ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW;ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D"
        ),
        "-p:AcaciaEnginePackageDefines=ACACIA_ENGINE_PACKAGE_ACACIA_UI%3BACACIA_ENGINE_PACKAGE_ACACIA_WINDOW%3BACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D"
    );
}

#[test]
fn managed_window_sources_follow_the_explicit_package_define() {
    let project = include_str!("../../../../../dotnet/Acacia/Engine/Acacia.Engine.csproj");
    let application = include_str!("../../../../../dotnet/Acacia/Engine/Application.cs");
    let player_settings = include_str!("../../../../../dotnet/Acacia/Engine/PlayerSettings.cs");

    assert!(project.contains("ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW"));
    for source in [
        "Cursor.cs",
        "CursorLockMode.cs",
        "CursorMode.cs",
        "Window.cs",
    ] {
        assert!(
            project.contains(&format!("<Compile Remove=\"{source}\" />")),
            "window-free managed builds must remove {source}"
        );
    }
    assert!(application
        .contains("#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW"));
    assert!(player_settings
        .contains("#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW"));
    assert!(player_settings
        .contains("#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDER"));
}

#[test]
fn package_script_projects_join_the_single_entry_build_graph() {
    let build_src = include_str!("../../build.rs");
    let managed_src = include_str!("../managed.rs");
    let managed_packages_src = include_str!("../managed_packages.rs");

    assert!(
        build_src.contains("mod managed_packages;"),
        "managed package script resolution must have a focused build module"
    );
    for token in [
        "resolve_package_script_projects",
        "ensure_web_has_no_package_script_exports",
        "including {} scripts from {} in the entry assembly graph",
    ] {
        assert!(
            managed_packages_src.contains(token),
            "managed_packages must own `{token}`"
        );
    }
    assert!(
        managed_src.contains("refresh_project_directory_build_props")
            && managed_src.contains("&package_script_projects"),
        "the entry build must receive resolved package project references"
    );
    assert!(
        !managed_packages_src.contains("NativeAotBuilder")
            && !managed_packages_src.contains("build_coreclr_project"),
        "package scripts must not be compiled as independent bootstraps or native libraries"
    );
}

#[test]
fn package_dependency_conversion_is_split_from_package_checkout() {
    let build_src = include_str!("../../build.rs");
    let packages_src = include_str!("../packages.rs");
    let package_dependencies_src = include_str!("../package_dependencies.rs");

    assert!(
        build_src.contains("mod package_dependencies;"),
        "package dependency conversion must have a focused build module"
    );
    assert!(
        !packages_src.contains("fn convert_raw_deps("),
        "package checkout module must not own manifest dependency conversion"
    );
    assert!(
        package_dependencies_src.contains("pub(super) fn convert_raw_deps("),
        "package dependency module must own manifest dependency conversion"
    );
    assert!(
        package_dependencies_src.contains("pub(super) fn parse_engine_version("),
        "package dependency module must own engine version parsing for resolution"
    );
}

#[test]
fn coreclr_builds_are_split_from_managed_orchestrator() {
    let build_src = include_str!("../../build.rs");
    let managed_src = include_str!("../managed.rs");
    let coreclr_src = include_str!("../managed_coreclr.rs");
    let msbuild_src = include_str!("../managed_msbuild.rs");

    assert!(
        build_src.contains("mod managed_coreclr;"),
        "CoreCLR build/publish commands must have a focused build module"
    );
    assert!(
        build_src.contains("mod managed_msbuild;"),
        "MSBuild property formatting must have a focused helper module"
    );
    assert!(
        !managed_src.contains("pub(super) fn build_coreclr_project("),
        "managed orchestrator must not own CoreCLR build command details"
    );
    assert!(
        coreclr_src.contains("pub(super) fn build_coreclr_project("),
        "managed_coreclr must own CoreCLR build command details"
    );
    assert!(
        coreclr_src.contains("pub(super) fn publish_coreclr_self_contained("),
        "managed_coreclr must own CoreCLR publish command details"
    );
    assert!(
        msbuild_src.contains("pub(super) fn msbuild_property_arg("),
        "managed_msbuild must own MSBuild property formatting"
    );
}

#[test]
fn content_group_asset_lookup_and_format_are_split_from_orchestrator() {
    let build_src = include_str!("../../build.rs");
    let orchestrator_src = include_str!("../content_groups.rs");
    let assets_src = include_str!("../content_group_assets.rs");
    let format_src = include_str!("../content_group_format.rs");

    for module in ["mod content_group_assets;", "mod content_group_format;"] {
        assert!(
            build_src.contains(module),
            "build module graph must declare `{module}`"
        );
    }
    assert!(
        assets_src.contains("struct CacheFileIndex"),
        "content_group_assets must own cache lookup"
    );
    assert!(
        !orchestrator_src.contains("struct CacheFileIndex"),
        "content_groups orchestrator must not own cache lookup"
    );
    assert!(
        format_src.contains("fn write_group_file"),
        "content_group_format must own group file encoding"
    );
    assert!(
        !orchestrator_src.contains("const GROUP_MAGIC"),
        "content_groups orchestrator must not own group binary format constants"
    );
}

#[test]
fn browser_managed_builds_are_owned_by_web_managed_module() {
    let managed_src = include_str!("../managed.rs");
    let web_managed_src = include_str!("../web_managed.rs");

    for token in [
        "build_web_csharp_project",
        "build_browser_engine_dll",
        "dotnet publish browser-wasm failed",
    ] {
        assert!(
            web_managed_src.contains(token),
            "web_managed must own `{token}`"
        );
    }
    assert!(
        !managed_src.contains("dotnet publish browser-wasm failed"),
        "managed orchestrator must not own browser-wasm publish details"
    );
}

#[test]
fn web_bridge_and_boot_config_are_split_from_web_managed_orchestrator() {
    let build_src = include_str!("../../build.rs");
    let web_managed_src = include_str!("../web_managed.rs");
    let web_bridge_src = include_str!("../web_bridge.rs");
    let web_boot_src = include_str!("../web_boot.rs");

    for module in ["mod web_bridge;", "mod web_boot;"] {
        assert!(
            build_src.contains(module),
            "build module graph must declare `{module}`"
        );
    }
    for token in [
        "fn write_web_bridge_artifacts",
        "fn emit_web_browser_exports_cs",
    ] {
        assert!(
            web_bridge_src.contains(token),
            "web_bridge must own `{token}`"
        );
        assert!(
            !web_managed_src.contains(token),
            "web_managed orchestrator must not own `{token}`"
        );
    }
    for token in [
        "fn write_dotnet_boot_config",
        "fn web_cache_token_for_files",
    ] {
        assert!(web_boot_src.contains(token), "web_boot must own `{token}`");
        assert!(
            !web_managed_src.contains(token),
            "web_managed orchestrator must not own `{token}`"
        );
    }
}

#[test]
fn web_browser_exports_use_uniform_reverse_dispatch() {
    let generated = emit_web_browser_exports_cs();
    assert!(generated.contains(&format!(
        "public static int BrowserManagedVersion() => {};",
        acacia_bindgen::WEB_MANAGED_ABI_V1
    )));
    assert!(
        generated.contains("public static int BrowserDispatchPacket(int packetPtr, int packetLen)")
    );
    assert!(generated
        .contains("checked((int)ScriptBridge.InvokeDispatchPacket((nint)packetPtr, checked((uint)packetLen)));"));
    for removed in [
        "BrowserOnAwake",
        "BrowserOnEnable",
        "BrowserOnDisable",
        "BrowserOnStart",
        "BrowserOnUpdate",
        "BrowserOnFixedUpdate",
        "BrowserOnLateUpdate",
        "BrowserOnDestroy",
        "BrowserOnReferencesCollected",
        "BrowserSwapEvents",
        "BrowserOnCollision3D",
        "BrowserOnTrigger3D",
        "BrowserOnCollision2D",
        "BrowserOnTrigger2D",
    ] {
        assert!(!generated.contains(removed));
    }
    assert!(!generated.contains("BrowserSyncToEcs"));
    assert!(!generated.contains("BrowserSyncFromEcs"));
    assert!(!generated.contains("unsafe"));
}

#[test]
fn web_bundle_project_policy_writes_fixed_canvas_size() {
    let dir = tempfile::tempdir().unwrap();
    let config = PlayerConfig {
        default_width: 800,
        default_height: 450,
        web_canvas_resize_policy: WebCanvasResizePolicy::Project,
        ..PlayerConfig::default()
    };

    write_web_bundle_files(dir.path(), "web-game", &config).unwrap();

    let html = std::fs::read_to_string(dir.path().join("index.html")).unwrap();
    assert!(html.contains("width: 800px;"));
    assert!(html.contains("height: 450px;"));
    assert!(html
        .contains(r#"<canvas id="acacia-canvas" tabindex="0" width="800" height="450"></canvas>"#));
}

#[test]
fn web_bundle_manual_policy_leaves_css_size_unset() {
    let dir = tempfile::tempdir().unwrap();
    let config = PlayerConfig {
        default_width: 640,
        default_height: 360,
        web_canvas_resize_policy: WebCanvasResizePolicy::Manual,
        ..PlayerConfig::default()
    };

    write_web_bundle_files(dir.path(), "web-game", &config).unwrap();

    let html = std::fs::read_to_string(dir.path().join("index.html")).unwrap();
    assert!(!html.contains("width: 100%;\n      height: 100%;\n      outline: none;"));
    assert!(!html.contains("width: 640px;"));
    assert!(html
        .contains(r#"<canvas id="acacia-canvas" tabindex="0" width="640" height="360"></canvas>"#));
}

#[test]
fn dotnet_boot_config_cache_busts_wasm_and_keeps_loader_js_names_plain() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("dotnet.native.wasm"), "wasm").unwrap();
    std::fs::write(dir.path().join("dotnet.native.js"), "native-js").unwrap();
    std::fs::write(dir.path().join("dotnet.runtime.js"), "runtime-js").unwrap();
    std::fs::write(dir.path().join("dotnet.diagnostics.js"), "diagnostics-js").unwrap();
    std::fs::write(dir.path().join("GameAssembly.dll"), "assembly").unwrap();

    write_dotnet_boot_config(dir.path(), "GameAssembly", Some("abc123")).unwrap();

    let boot = std::fs::read_to_string(dir.path().join("dotnet.boot.js")).unwrap();
    assert!(boot.contains(r#"{ name: "dotnet.native.wasm?v=abc123" }"#));
    assert!(boot.contains(r#"{ name: "dotnet.native.js" }"#));
    assert!(boot.contains(r#"{ name: "dotnet.runtime.js" }"#));
    assert!(boot.contains(r#"{ name: "dotnet.diagnostics.js" }"#));
    assert!(boot.contains(r#"{ name: "GameAssembly.dll" }"#));
    assert!(!boot.contains(r#"dotnet.native.js?v="#));
    assert!(!boot.contains(r#"dotnet.runtime.js?v="#));
    assert!(!boot.contains(r#"dotnet.diagnostics.js?v="#));
}

#[test]
fn web_bundle_copies_project_public_web_assets() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path().join("project");
    let output_dir = dir.path().join("bundle");
    std::fs::create_dir_all(project_dir.join("web/config")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "web-public"

[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    std::fs::write(project_dir.join("web/config/multiplayer.json"), b"{}").unwrap();

    let ctx = BuildContext::new(&project_dir, BuildProfile::Dev, TargetPlatform::Web).unwrap();
    copy_web_public_assets(&ctx, &output_dir).unwrap();

    assert_eq!(
        std::fs::read_to_string(output_dir.join("config/multiplayer.json")).unwrap(),
        "{}"
    );
}

#[test]
fn reset_build_data_dir_removes_stale_payloads() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "clean-build"

[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Web).unwrap();
    let stale = ctx.build_dir.join("data/scenes/stale.bin");
    std::fs::create_dir_all(stale.parent().unwrap()).unwrap();
    std::fs::write(&stale, b"stale").unwrap();

    reset_build_data_dir(&ctx).unwrap();

    assert!(!stale.exists());
    assert!(ctx.build_dir.join("data").is_dir());
}

#[test]
fn empty_import_succeeds() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::create_dir_all(project_dir.join("assets")).unwrap();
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
    step_import(&ctx).unwrap();
}

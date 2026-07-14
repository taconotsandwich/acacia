use super::content_group_assets::{
    type_name_for_registry_entry, type_name_from_path, CacheFileIndex,
};
use super::content_groups::parse_compression;
use super::native_plugins::{
    acquire_native_plugin_build_lock, configure_native_plugin_server_build,
    dylib_filename_for_target, native_plugin_dylib_output_path,
    native_plugin_staticlib_output_path, snapshot_native_plugin_artifact,
    staticlib_filename_for_target,
};
use super::runtime::{
    remove_runtime_build_receipt, runtime_target_abi_matches_host, write_runtime_build_receipt,
    RuntimeBuildReceipt, RUNTIME_BUILD_RECEIPT,
};
use super::runtime_manifest::RuntimeManifest;
use super::runtime_toolchain::windows_gnu_cross_toolchain_required;
use super::*;
use acacia_core::AssetId;
use acacia_loader::{catalog::Compression, BinaryCatalog, Catalog};
use std::path::PathBuf;
use std::str::FromStr;

fn write_settings_file(project_dir: &std::path::Path, relative: &str, content: &str) {
    let path = project_dir.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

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
    assert_eq!(ctx.manifest.project.name, "test-game");
    assert_eq!(
        ctx.build_dir,
        project_dir.join("build/x86_64-unknown-linux-gnu/dev")
    );
    assert_eq!(ctx.cache_dir, project_dir.join(".acacia-cache"));
    assert_eq!(ctx.asset_dir, project_dir.join("assets"));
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

    assert_eq!(server.build_dir, client.build_dir.join("server"));
    assert_eq!(client.cache_dir, project_dir.join(".acacia-cache"));
    assert_eq!(server.cache_dir, project_dir.join(".acacia-cache/server"));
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
    assert!(html.contains("width: 100vw;"));
    assert!(html.contains("height: 100vh;"));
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
    assert!(main.contains(r#"gpu.requestAdapter({ powerPreference: "high-performance" })"#));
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
    let project = include_str!("../../../../dotnet/Acacia/Engine/Acacia.Engine.csproj");
    let application = include_str!("../../../../dotnet/Acacia/Engine/Application.cs");
    let player_settings = include_str!("../../../../dotnet/Acacia/Engine/PlayerSettings.cs");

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
    let build_src = include_str!("../build.rs");
    let managed_src = include_str!("managed.rs");
    let managed_packages_src = include_str!("managed_packages.rs");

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
    let build_src = include_str!("../build.rs");
    let packages_src = include_str!("packages.rs");
    let package_dependencies_src = include_str!("package_dependencies.rs");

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
    let build_src = include_str!("../build.rs");
    let managed_src = include_str!("managed.rs");
    let coreclr_src = include_str!("managed_coreclr.rs");
    let msbuild_src = include_str!("managed_msbuild.rs");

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
    let build_src = include_str!("../build.rs");
    let orchestrator_src = include_str!("content_groups.rs");
    let assets_src = include_str!("content_group_assets.rs");
    let format_src = include_str!("content_group_format.rs");

    for module in ["mod content_group_assets;", "mod content_group_format;"] {
        assert!(
            build_src.contains(module),
            "build module graph must declare `{module}`"
        );
    }
    for token in ["struct CacheFileIndex", "fn type_name_for_registry_entry"] {
        assert!(
            assets_src.contains(token),
            "content_group_assets must own `{token}`"
        );
        assert!(
            !orchestrator_src.contains(token),
            "content_groups orchestrator must not own `{token}`"
        );
    }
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
    let managed_src = include_str!("managed.rs");
    let web_managed_src = include_str!("web_managed.rs");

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
    let build_src = include_str!("../build.rs");
    let web_managed_src = include_str!("web_managed.rs");
    let web_bridge_src = include_str!("web_bridge.rs");
    let web_boot_src = include_str!("web_boot.rs");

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
    assert!(generated.contains("public static int BrowserManagedVersion() => 5;"));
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
    assert!(!html.contains("width: 100vw;"));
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

#[test]
fn import_preserves_preassigned_asset_ids() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    let fixed_id = AssetId::from_uuid(uuid::Uuid::from_u128(
        0x11111111_2222_3333_4444_555555555555,
    ));

    std::fs::create_dir_all(project_dir.join("assets/data")).unwrap();
    std::fs::write(project_dir.join("assets/data/payload.txt"), b"payload").unwrap();
    std::fs::write(
        project_dir.join("assets.registry"),
        format!(
            r#"
[[assets]]
id = "{fixed_id}"
path = "assets/data/payload.txt"
type_name = "TextAsset"
"#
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
    step_import(&ctx).unwrap();

    // Step 1 keys the cache directory by platform profile: the default
    // profile name is `"desktop"`.
    assert!(ctx
        .cache_dir
        .join("desktop")
        .join(format!("{fixed_id}.bin"))
        .exists());
    let registry_source = std::fs::read_to_string(project_dir.join("assets.registry")).unwrap();
    let registry = acacia_asset::AssetRegistry::from_toml(&registry_source).unwrap();
    assert!(registry.lookup(fixed_id).is_some());
}

#[test]
fn cache_file_index_prefers_target_profile_over_desktop() {
    let dir = tempfile::tempdir().unwrap();
    let cache_dir = dir.path().join(".acacia-cache");
    let id = AssetId::new();

    std::fs::create_dir_all(cache_dir.join("web")).unwrap();
    std::fs::create_dir_all(cache_dir.join("desktop")).unwrap();
    let web_path = cache_dir.join("web").join(format!("{id}.tex"));
    let desktop_path = cache_dir.join("desktop").join(format!("{id}.bin"));
    std::fs::write(&web_path, b"web").unwrap();
    std::fs::write(&desktop_path, b"desktop").unwrap();

    let index = CacheFileIndex::build(&cache_dir, "web").unwrap();
    assert_eq!(index.lookup(id).as_deref(), Some(web_path.as_path()));
}

#[test]
fn build_step_generates_project_audio_buses() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::create_dir_all(project_dir.join("settings/project")).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/scripts")).unwrap();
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
    std::fs::write(
        project_dir.join("settings/project/audio_mixer.toml"),
        r#"
[[buses]]
name = "Master"
id = 0

[[buses]]
name = "Music"
id = 1
parent = "Master"
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_generate_project_audio_buses(&ctx).unwrap();

    let generated =
        std::fs::read_to_string(project_dir.join("assets/scripts/ProjectAudioBuses.g.cs")).unwrap();
    assert!(generated.contains("namespace TestGame.Scripts;"));
    assert!(generated.contains("public static AudioBusId Music => new(1u);"));
}

#[test]
fn scaffold_project_registry_and_world_refs_are_valid() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("scaffold-project");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/scaffold-project");
    copy_dir_recursive(&fixture, &project_dir).unwrap();

    let registry_path = project_dir.join("assets.registry");
    let registry_source = std::fs::read_to_string(&registry_path).unwrap();
    let registry = acacia_asset::AssetRegistry::from_toml(&registry_source).unwrap();

    for entry in registry.all_entries() {
        let asset_path = project_dir.join("assets").join(&entry.path);
        assert!(
            asset_path.exists(),
            "missing scaffold project asset {} for {}",
            asset_path.display(),
            entry.id
        );
    }

    let worlds_dir = project_dir.join("assets/worlds");
    for world_path in walk_files(&worlds_dir).unwrap() {
        if world_path.extension().and_then(|ext| ext.to_str()) != Some("acacia") {
            continue;
        }
        let source = std::fs::read_to_string(&world_path).unwrap();
        let value = toml::from_str::<toml::Value>(&source).unwrap();
        let mut refs = Vec::new();
        collect_asset_ids_from_toml(&value, &mut refs);
        for asset_id in refs {
            assert!(
                registry.lookup(asset_id).is_some(),
                "scaffold project world {} references unregistered asset {}",
                world_path.display(),
                asset_id
            );
        }
    }
}

fn collect_asset_ids_from_toml(value: &toml::Value, out: &mut Vec<AssetId>) {
    match value {
        toml::Value::String(value) => {
            if let Ok(id) = AssetId::from_str(value) {
                out.push(id);
            }
        }
        toml::Value::Array(values) => {
            for value in values {
                collect_asset_ids_from_toml(value, out);
            }
        }
        toml::Value::Table(values) => {
            for (key, value) in values {
                // `id`/`parent` carry node-identity UUIDs, not asset refs.
                if key == "id" || key == "parent" {
                    continue;
                }
                collect_asset_ids_from_toml(value, out);
            }
        }
        _ => {}
    }
}

#[test]
fn pack_complex_tree_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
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

    std::fs::create_dir_all(project_dir.join("assets/node-assets")).unwrap();
    let node_asset_toml = r#"[node_file]
id = "00000000-0000-0000-0000-000000000101"
name = "enemy-grunt"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000110"
name = "EnemyGrunt"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.Health]
max_hp = 100
"#;
    std::fs::write(
        project_dir.join("assets/node-assets/enemy_grunt.acacia"),
        node_asset_toml,
    )
    .unwrap();

    let tree_toml = r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "complex-tree"
format_version = 1

[node_file.settings]
ambient_color = [0.2, 0.2, 0.3]

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "environment"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-000000000020"
name = "player"
order = 1
dimension = "3d"
parent = "00000000-0000-0000-0000-000000000010"

[node.transform_3d]
position = [5.0, 0.0, 3.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.MeshRenderer3D]
mesh = "assets://meshes/character.glb"
material = "assets://materials/default.material"

[node.components.Rigidbody3D]
mass = 80.0
use_gravity = true

[[node]]
id = "00000000-0000-0000-0000-000000000030"
name = "enemy-instance"
order = 2
dimension = "3d"
instance = "assets/node-assets/enemy_grunt.acacia"

[node.transform_3d]
position = [10.0, 0.0, -5.0]
rotation = [0.0, 0.7071, 0.0, 0.7071]
scale = [1.0, 1.0, 1.0]

[node.overrides.components.Health]
max_hp = 50
"#;
    std::fs::write(project_dir.join("assets/worlds/complex.acacia"), tree_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_pack_nodes(&ctx).unwrap();

    let bin_path = ctx.build_dir.join("data/worlds/complex.bin");
    assert!(bin_path.exists());

    let bin_data = std::fs::read(&bin_path).unwrap();
    let roundtrip = acacia_node::binary::read_binary(&bin_data).unwrap();
    assert_eq!(roundtrip.header.name, "complex-tree");
    assert_eq!(roundtrip.header.settings.ambient_color, [0.2, 0.2, 0.3]);
    assert_eq!(roundtrip.nodes.len(), 3);

    assert_eq!(roundtrip.nodes[0].name, "environment");
    assert!(roundtrip.nodes[0].parent.is_none());

    assert_eq!(roundtrip.nodes[1].name, "player");
    assert!(roundtrip.nodes[1].parent.is_some());
    assert!(roundtrip.nodes[1].components.contains_key("MeshRenderer3D"));
    assert!(roundtrip.nodes[1].components.contains_key("Rigidbody3D"));

    assert_eq!(roundtrip.nodes[2].name, "enemy-instance");
    assert!(roundtrip.nodes[2].instance.is_none());
    assert!(roundtrip.nodes[2].overrides.is_none());
    let health = roundtrip.nodes[2].components["Health"].as_table().unwrap();
    assert_eq!(health["max_hp"].as_integer(), Some(50));
}

#[test]
fn pack_2d_tree_round_trip_as_acnd() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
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

    let tree_toml = r#"[node_file]
id = "10000000-0000-0000-0000-000000000001"
name = "two-d-tree"
format_version = 1

[[node]]
id = "20000000-0000-0000-0000-000000000001"
name = "camera"
order = 0

[node.transform_2d]
position = [10.0, 20.0]
rotation = 0.25
scale = [1.0, 1.0]
"#;
    std::fs::write(project_dir.join("assets/worlds/main.acacia"), tree_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_pack_nodes(&ctx).unwrap();

    let bin_path = ctx.build_dir.join("data/worlds/main.bin");
    let bin_data = std::fs::read(&bin_path).unwrap();
    assert_eq!(&bin_data[0..4], b"ACND");
    let roundtrip = acacia_node::binary::read_binary(&bin_data).unwrap();
    let transform_2d = roundtrip.nodes[0]
        .transform_2d
        .as_ref()
        .expect("2D transform should be preserved in binary");
    assert_eq!(transform_2d.position, [10.0, 20.0]);
    assert_eq!(transform_2d.rotation, 0.25);
}

#[test]
fn pack_scripted_node_requires_compiled_field_map() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "scripted-pack"
[engine]
version = "0.1.0"
[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        r#"[node_file]
id = "10000000-0000-0000-0000-000000000001"
name = "scripted"
format_version = 1

[[node]]
id = "20000000-0000-0000-0000-000000000001"
name = "root"
order = 0

[node.scripts."Game.Player"]
Speed = 4.0
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let error = step_pack_nodes(&ctx).expect_err("scripted worlds need compiled metadata");
    assert!(
        error.to_string().contains("without compiled field_map.bin"),
        "unexpected error: {error}"
    );
}

#[test]
fn pack_rejects_stale_field_map_version() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::create_dir_all(project_dir.join("assets/scripts")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "stale-map"
[engine]
version = "0.1.0"
[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/scripts/Game.csproj"),
        "<Project />",
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let output = ctx.build_dir.join("scripts-native");
    std::fs::create_dir_all(&output).unwrap();
    let mut field_map = b"ACSF".to_vec();
    field_map.extend_from_slice(&4u16.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    std::fs::write(output.join("field_map.bin"), field_map).unwrap();
    std::fs::write(
        output.join("behavior_manifest.json"),
        r#"{"schemaVersion":1,"behaviors":[]}"#,
    )
    .unwrap();

    let error = step_pack_nodes(&ctx).expect_err("v4 field maps must be rejected");
    assert!(
        error
            .to_string()
            .contains("unsupported field_map version: 4"),
        "unexpected error: {error}"
    );
}

#[test]
fn pack_preserves_zero_field_behavior_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::create_dir_all(project_dir.join("assets/scripts")).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "fieldless-script"
[engine]
version = "0.1.0"
[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/scripts/Game.csproj"),
        "<Project />",
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        r#"[node_file]
id = "50000000-0000-0000-0000-000000000001"
name = "fieldless"
format_version = 1

[[node]]
id = "60000000-0000-0000-0000-000000000001"
name = "root"
order = 0

[node.scripts."Game.Marker"]
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let output = ctx.build_dir.join("scripts-native");
    std::fs::create_dir_all(&output).unwrap();
    let type_id = 8616584889046387480u64;
    let layout_fingerprint = acacia_scripting_core::field_map::seal_script_layout_fingerprint(
        acacia_scripting_core::field_map::FieldBlobEntry {
            network_schema_id: 0,
            type_id,
            layout_fingerprint: 0,
            type_aliases: Vec::new(),
            blob_size: 0,
            blob_alignment: 1,
            fields: Vec::new(),
            dynamic_fields: Vec::new(),
            default_blob: Vec::new(),
            dynamic_defaults: Vec::new(),
        },
    )
    .unwrap()
    .layout_fingerprint;
    let mut field_map = b"ACSF".to_vec();
    field_map.extend_from_slice(&acacia_scripting_core::field_map::VERSION.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    field_map.extend_from_slice(&1u16.to_le_bytes());
    field_map.extend_from_slice(&type_id.to_le_bytes());
    field_map.extend_from_slice(&layout_fingerprint.to_le_bytes());
    field_map.extend_from_slice(&0u64.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    field_map.extend_from_slice(&0u32.to_le_bytes());
    field_map.extend_from_slice(&1u32.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    field_map.extend_from_slice(&2u32.to_le_bytes());
    field_map.extend_from_slice(b"{}");
    field_map.extend_from_slice(&0u16.to_le_bytes());
    std::fs::write(output.join("field_map.bin"), field_map).unwrap();
    std::fs::write(
        output.join("behavior_manifest.json"),
        r#"{"schemaVersion":1,"behaviors":[{"fullName":"Game.Marker","name":"Marker","typeId":8616584889046387480,"callbackMask":0,"dimension":"general"}]}"#,
    )
    .unwrap();

    step_pack_nodes(&ctx).unwrap();
    let packed = std::fs::read(ctx.build_dir.join("data/worlds/main.bin")).unwrap();
    let roundtrip = acacia_node::binary::read_binary(&packed).unwrap();
    assert!(roundtrip.nodes[0].scripts.contains_key("Game.Marker"));
}

#[test]
fn pack_tree_rejects_conflicting_transform_tables() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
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

    let tree_toml = r#"[node_file]
id = "30000000-0000-0000-0000-000000000001"
name = "bad-tree"
format_version = 1

[[node]]
id = "40000000-0000-0000-0000-000000000001"
name = "bad"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#;
    std::fs::write(project_dir.join("assets/worlds/main.acacia"), tree_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let error = step_pack_nodes(&ctx).expect_err("conflicting transforms should fail packing");
    assert!(
        error
            .to_string()
            .contains("both [node.transform_3d] and [node.transform_2d]"),
        "unexpected error: {error}"
    );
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
    let manifest_text = std::fs::read_to_string(ctx.build_dir.join("data/runtime.toml"))
        .expect("runtime manifest should exist");
    let manifest: RuntimeManifest = toml::from_str(&manifest_text).unwrap();
    assert_eq!(
        manifest.startup_node_bin.as_deref(),
        Some("worlds/levels/start.bin")
    );
    assert_eq!(manifest.max_save_slots, 10);
    assert_eq!(manifest.persistence_encryption, "none");
    assert_eq!(manifest.persistence_integrity, "none");
    assert_eq!(manifest.persistence_secret_key_env, None);
    assert_eq!(manifest.engine_packages, vec!["acacia-core".to_string()]);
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
    let manifest_text = std::fs::read_to_string(ctx.build_dir.join("data/runtime.toml"))
        .expect("runtime manifest should exist");
    let manifest: RuntimeManifest = toml::from_str(&manifest_text).unwrap();
    assert_eq!(
        manifest.startup_node_bin.as_deref(),
        Some("scenes/main.runtime.bin")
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

    let manifest_text = std::fs::read_to_string(ctx.build_dir.join("data/runtime.toml"))
        .expect("runtime manifest should exist");
    let manifest: RuntimeManifest = toml::from_str(&manifest_text).unwrap();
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

    let manifest_text = std::fs::read_to_string(ctx.build_dir.join("data/runtime.toml"))
        .expect("runtime manifest should exist");
    assert!(
        manifest_text.contains("isometric_angle"),
        "runtime.toml should contain isometric_angle when set"
    );
    let manifest: RuntimeManifest = toml::from_str(&manifest_text).unwrap();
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

    let manifest_text = std::fs::read_to_string(ctx.build_dir.join("data/runtime.toml"))
        .expect("runtime manifest should exist");
    assert!(
        !manifest_text.contains("isometric_angle"),
        "runtime.toml should NOT contain isometric_angle when not set"
    );
    assert!(
        !manifest_text.contains("y_sort_scale"),
        "runtime.toml should NOT contain y_sort_scale when not set"
    );
    let manifest: RuntimeManifest = toml::from_str(&manifest_text).unwrap();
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

    let runtime = std::fs::read_to_string(ctx.build_dir.join("data/runtime.toml")).unwrap();
    assert!(runtime.contains("settings/project/layers.acaciadata"));
    assert!(runtime.contains("settings/player/player.acaciadata"));
    assert!(!runtime.contains("settings/user/editor.acaciadata"));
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
        "max_save_slots = 5\nencryption = \"aes_256_gcm\"\nintegrity = \"hmac_sha256\"\nsecret_key_env = \"ACACIA_SAVE_KEY\"\n",
    );

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let manifest_text = std::fs::read_to_string(ctx.build_dir.join("data/runtime.toml"))
        .expect("runtime manifest should exist");
    let manifest: RuntimeManifest = toml::from_str(&manifest_text).unwrap();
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
fn browser_targets_use_absolute_generated_paths() {
    let dir = tempfile::tempdir().unwrap();
    let scripts_dir = dir.path().join("assets/scripts");
    std::fs::create_dir_all(&scripts_dir).unwrap();
    let csproj = scripts_dir.join("GameAssembly.csproj");
    std::fs::write(&csproj, "<Project />").unwrap();

    let extra_compile = Path::new(".acacia-cache/web-bridge/AcaciaBrowserExports.g.cs");
    let engine_dll = Path::new(".acacia-cache/browser-engine/Acacia.Engine.dll");
    let injected = inject_source_generator_targets_with_extra_compile(
        &csproj,
        Some(extra_compile),
        Some(engine_dll),
    )
    .unwrap();
    let targets_path = injected.path.clone().unwrap();
    let targets = std::fs::read_to_string(&targets_path).unwrap();
    let cwd = std::env::current_dir().unwrap();

    assert!(targets.contains(&cwd.join(extra_compile).display().to_string()));
    assert!(targets.contains(&cwd.join(engine_dll).display().to_string()));
    assert!(!targets.contains("AllowUnsafeBlocks"));

    injected.cleanup().unwrap();
    assert!(!targets_path.exists());
}

#[test]
fn browser_targets_scope_entry_only_app_properties_to_the_entry() {
    // Multi-assembly web builds run `dotnet publish <entry>` with app/exe-only
    // properties (OutputType=Exe, StartupObject) as globals; those propagate into
    // every ProjectReference build. The injected targets must (a) compile the
    // entry-only browser exports source only in the entry assembly, and (b)
    // undefine the exe-only properties for referenced projects so libraries build
    // as libraries rather than failing with "no Main".
    let dir = tempfile::tempdir().unwrap();
    let scripts_dir = dir.path().join("assets/scripts");
    std::fs::create_dir_all(&scripts_dir).unwrap();
    let csproj = scripts_dir.join("GameAssembly.csproj");
    std::fs::write(&csproj, "<Project />").unwrap();

    let extra_compile = Path::new(".acacia-cache/web-bridge/AcaciaBrowserExports.g.cs");
    let engine_dll = Path::new(".acacia-cache/browser-engine/Acacia.Engine.dll");
    let injected = inject_source_generator_targets_with_extra_compile(
        &csproj,
        Some(extra_compile),
        Some(engine_dll),
    )
    .unwrap();
    let targets_path = injected.path.clone().unwrap();
    let targets = std::fs::read_to_string(&targets_path).unwrap();

    // The browser exports compile item is gated on the entry assembly, not just
    // AcaciaBrowser, so referenced libraries never compile the entry-only
    // GeneratedRuntimeBootstrap-dependent source.
    assert!(
        targets.contains("'$(AcaciaBrowser)' == 'true' And '$(AcaciaEntryAssembly)' == 'true'"),
        "browser exports must be gated on the entry assembly:\n{targets}"
    );
    // The exe-only global properties are undefined for ProjectReference builds.
    assert!(
        targets.contains("<UndefineProperties>")
            && targets.contains("OutputType")
            && targets.contains("StartupObject"),
        "ProjectReferences must undefine OutputType/StartupObject for the browser build:\n{targets}"
    );

    injected.cleanup().unwrap();
    assert!(!targets_path.exists());
}

#[test]
fn coreclr_source_generator_project_reference_removes_game_global_properties() {
    let dir = tempfile::tempdir().unwrap();
    let scripts_dir = dir.path().join("assets/scripts");
    std::fs::create_dir_all(&scripts_dir).unwrap();
    let csproj = scripts_dir.join("GameAssembly.csproj");
    std::fs::write(&csproj, "<Project />").unwrap();

    let injected = inject_source_generator_targets_with_extra_compile(&csproj, None, None).unwrap();
    let targets_path = injected.path.clone().unwrap();
    let targets = std::fs::read_to_string(&targets_path).unwrap();
    let generator_reference = targets
        .split_once("<ProjectReference Include=\"")
        .and_then(|(_, tail)| tail.split_once(" />"))
        .map(|(reference, _)| reference)
        .expect("generated targets must contain the source-generator ProjectReference");

    assert!(
        generator_reference.contains("Acacia.SourceGenerator.csproj"),
        "isolated ProjectReference must target the source generator:\n{generator_reference}"
    );
    assert!(
        generator_reference.contains("GlobalPropertiesToRemove=\""),
        "source-generator ProjectReference must remove inherited global properties:\n{generator_reference}"
    );
    for property in [
        "BaseOutputPath",
        "BaseIntermediateOutputPath",
        "AcaciaGameAssembly",
        "AcaciaEntryAssembly",
        "AcaciaEnginePackageDefines",
        "AcaciaMetadataAssemblyList",
        "DirectoryBuildPropsPath",
        "DirectoryBuildTargetsPath",
    ] {
        assert!(
            generator_reference.contains(property),
            "source-generator ProjectReference must remove {property}:\n{generator_reference}"
        );
    }

    injected.cleanup().unwrap();
    assert!(!targets_path.exists());
}

#[test]
fn coreclr_source_generator_restore_is_isolated_from_entry_restore() {
    let dir = tempfile::tempdir().unwrap();
    let scripts_dir = dir.path().join("assets/scripts");
    std::fs::create_dir_all(&scripts_dir).unwrap();
    let csproj = scripts_dir.join("GameAssembly.csproj");
    std::fs::write(&csproj, "<Project />").unwrap();

    let injected = inject_source_generator_targets_with_extra_compile(&csproj, None, None).unwrap();
    let targets_path = injected.path.clone().unwrap();
    let targets = std::fs::read_to_string(&targets_path).unwrap();
    let (before_prepare_target, prepare_target_and_after) = targets
        .split_once("<Target Name=\"AcaciaPrepareSourceGeneratorProjectReference\"")
        .expect("generated targets must prepare the source-generator reference dynamically");
    let prepare_target = prepare_target_and_after
        .split_once("</Target>")
        .map(|(target, _)| target)
        .expect("source-generator preparation target must be closed");

    assert!(
        !before_prepare_target.contains("Acacia.SourceGenerator.csproj"),
        "the source generator must not be a static ProjectReference in NuGet's entry restore graph:\n{before_prepare_target}"
    );
    assert!(prepare_target.contains("BeforeTargets=\"AssignProjectConfiguration\""));
    assert!(prepare_target.contains("<MSBuild Projects=\""));
    assert!(prepare_target.contains("Targets=\"Restore\""));
    assert!(prepare_target.contains("RemoveProperties=\""));
    assert!(prepare_target.contains("<ProjectReference Include=\""));
    for property in [
        "BaseOutputPath",
        "BaseIntermediateOutputPath",
        "AcaciaGameAssembly",
        "AcaciaEntryAssembly",
        "AcaciaEnginePackageDefines",
        "AcaciaMetadataAssemblyList",
        "DirectoryBuildPropsPath",
        "DirectoryBuildTargetsPath",
    ] {
        assert_eq!(
            prepare_target.matches(property).count(),
            2,
            "restore and build reference must both remove {property}:\n{prepare_target}"
        );
    }

    injected.cleanup().unwrap();
    assert!(!targets_path.exists());
}

#[test]
fn browser_publish_cache_cleanup_removes_only_browser_wasm_slices() {
    let dir = tempfile::tempdir().unwrap();
    let scripts_dir = dir.path().join("assets/scripts");
    std::fs::create_dir_all(&scripts_dir).unwrap();
    let csproj = scripts_dir.join("GameAssembly.csproj");
    std::fs::write(&csproj, "<Project />").unwrap();

    let browser_bin = scripts_dir.join("bin/Debug/net10.0/browser-wasm");
    let normal_bin = scripts_dir.join("bin/Debug/net10.0/native");
    let browser_obj = scripts_dir.join("obj/Debug/net10.0/browser-wasm");
    let browser_relink = browser_obj.join("wasm/for-publish");
    let normal_obj = scripts_dir.join("obj/Debug/net10.0/ref");
    let cache_browser_bin = dir
        .path()
        .join(".acacia-cache/scripts/bin/Debug/net10.0/browser-wasm");
    let cache_normal_bin = dir
        .path()
        .join(".acacia-cache/scripts/bin/Debug/net10.0/native");
    let cache_browser_obj = dir
        .path()
        .join(".acacia-cache/scripts/obj/Debug/net10.0/browser-wasm");
    let cache_browser_relink = cache_browser_obj.join("wasm/for-publish");
    let cache_normal_obj = dir
        .path()
        .join(".acacia-cache/scripts/obj/Debug/net10.0/ref");
    std::fs::create_dir_all(&browser_bin).unwrap();
    std::fs::create_dir_all(&normal_bin).unwrap();
    std::fs::create_dir_all(&browser_relink).unwrap();
    std::fs::create_dir_all(&normal_obj).unwrap();
    std::fs::create_dir_all(&cache_browser_bin).unwrap();
    std::fs::create_dir_all(&cache_normal_bin).unwrap();
    std::fs::create_dir_all(&cache_browser_relink).unwrap();
    std::fs::create_dir_all(&cache_normal_obj).unwrap();
    std::fs::write(browser_bin.join("Acacia.Engine.dll"), "stale").unwrap();
    std::fs::write(normal_bin.join("keep.dll"), "keep").unwrap();
    std::fs::write(browser_relink.join("pinvoke-table.h"), "stale").unwrap();
    std::fs::write(browser_obj.join("keep.txt"), "keep").unwrap();
    std::fs::write(normal_obj.join("keep.txt"), "keep").unwrap();
    std::fs::write(cache_browser_bin.join("Acacia.Engine.dll"), "stale").unwrap();
    std::fs::write(cache_normal_bin.join("keep.dll"), "keep").unwrap();
    std::fs::write(cache_browser_relink.join("pinvoke-table.h"), "stale").unwrap();
    std::fs::write(cache_browser_obj.join("keep.txt"), "keep").unwrap();
    std::fs::write(cache_normal_obj.join("keep.txt"), "keep").unwrap();

    clean_browser_wasm_publish_cache(dir.path(), &csproj, "Debug").unwrap();

    assert!(!browser_bin.exists());
    assert!(browser_obj.join("keep.txt").exists());
    assert!(!browser_relink.exists());
    assert!(normal_bin.join("keep.dll").exists());
    assert!(normal_obj.join("keep.txt").exists());
    assert!(!cache_browser_bin.exists());
    assert!(cache_browser_obj.join("keep.txt").exists());
    assert!(!cache_browser_relink.exists());
    assert!(cache_normal_bin.join("keep.dll").exists());
    assert!(cache_normal_obj.join("keep.txt").exists());
}

#[test]
fn locked_wasm_bindgen_version_reads_cargo_lock_package() {
    let version = locked_wasm_bindgen_version_from_str(
        r#"
[[package]]
name = "other"
version = "1.0.0"

[[package]]
name = "wasm-bindgen"
version = "0.2.123"
"#,
    )
    .unwrap();

    assert_eq!(version, "0.2.123");
}

#[test]
fn step4_compile_runtime_uses_expected_cargo_targets() {
    assert_eq!(
        runtime_cargo_target_args(TargetPlatform::Linux),
        vec!["--bin", "acacia-runtime"]
    );
    assert_eq!(
        runtime_cargo_target_args(TargetPlatform::Windows),
        vec!["--bin", "acacia-runtime"]
    );
    assert_eq!(
        runtime_cargo_target_args(TargetPlatform::MacOS),
        vec!["--bin", "acacia-runtime"]
    );
    assert_eq!(
        runtime_cargo_target_args(TargetPlatform::Android),
        vec!["--lib"]
    );
    // iOS builds only the staticlib via `cargo rustc --crate-type staticlib`,
    // suppressing the unused cdylib whose link fails on the statically-linked
    // managed entry points (see runtime_cargo_target_args).
    assert_eq!(
        runtime_cargo_target_args(TargetPlatform::Ios),
        vec!["--lib", "--crate-type", "staticlib"]
    );
    assert_eq!(
        runtime_cargo_target_args(TargetPlatform::IosSimulator),
        vec!["--lib", "--crate-type", "staticlib"]
    );
}

#[test]
fn step4_compile_runtime_uses_rustc_only_for_ios() {
    assert_eq!(runtime_cargo_subcommand(TargetPlatform::Ios), "rustc");
    assert_eq!(
        runtime_cargo_subcommand(TargetPlatform::IosSimulator),
        "rustc"
    );
    assert_eq!(runtime_cargo_subcommand(TargetPlatform::Android), "build");
    assert_eq!(runtime_cargo_subcommand(TargetPlatform::MacOS), "build");
    assert_eq!(runtime_cargo_subcommand(TargetPlatform::Web), "build");
}

#[test]
fn runtime_build_receipt_records_exact_locked_cargo_input() {
    let dir = tempfile::tempdir().unwrap();
    write_runtime_build_receipt(dir.path(), "build", Some("acacia-core,acacia-net,server"))
        .unwrap();

    let encoded = std::fs::read_to_string(dir.path().join(RUNTIME_BUILD_RECEIPT)).unwrap();
    let receipt: RuntimeBuildReceipt = toml::from_str(&encoded).unwrap();
    assert_eq!(
        receipt,
        RuntimeBuildReceipt {
            version: 1,
            package: "acacia-runtime".to_string(),
            subcommand: "build".to_string(),
            locked: true,
            default_features: true,
            cargo_features: Some("acacia-core,acacia-net,server".to_string()),
        }
    );

    remove_runtime_build_receipt(dir.path()).unwrap();
    assert!(!dir.path().join(RUNTIME_BUILD_RECEIPT).exists());
}

#[test]
fn server_runtime_uses_shared_host_target_only_for_matching_architecture() {
    let os_host = TargetPlatform::detect_host();
    assert!(runtime_uses_host_target(os_host, false));
    assert_eq!(
        runtime_uses_host_target(os_host, true),
        TargetPlatform::detect_native_host() == Some(os_host)
    );
}

#[test]
fn server_runtime_features_replace_presentation_with_simulation_data() {
    let packages = acacia_engine_packages::resolve_engine_packages([
        "acacia-light2d",
        "acacia-ui",
        "acacia-timeline",
        "acacia-physics2d",
        "acacia-net",
    ])
    .unwrap();

    let features = runtime_cargo_features_for_build(&packages, true, TargetPlatform::Linux);

    assert!(features.contains(&"server".to_string()));
    assert!(features.contains(&"acacia-core".to_string()));
    assert!(features.contains(&"internal-server-tilemap".to_string()));
    assert!(features.contains(&"acacia-physics2d".to_string()));
    assert!(features.contains(&"acacia-animation".to_string()));
    assert!(features.contains(&"acacia-net".to_string()));
    for excluded in [
        "acacia-input",
        "acacia-render",
        "acacia-render2d",
        "acacia-light2d",
        "acacia-ui",
        "acacia-audio",
        "acacia-window",
        "acacia-timeline",
    ] {
        assert!(
            !features.contains(&excluded.to_string()),
            "server runtime features should not include {excluded}: {features:?}"
        );
    }
}

#[test]
fn http_package_keeps_native_server_code_out_of_client_builds() {
    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-http"]).unwrap();

    let client = runtime_cargo_features_for_build(&packages, false, TargetPlatform::Linux);
    let server = runtime_cargo_features_for_build(&packages, true, TargetPlatform::Linux);

    assert!(client.contains(&"acacia-http".to_string()));
    assert!(!client.contains(&"internal-server-http".to_string()));
    assert!(server.contains(&"internal-server-http".to_string()));
}

#[test]
fn server_runtime_features_keep_terrain_and_cloth_simulation() {
    let packages =
        acacia_engine_packages::resolve_engine_packages(["acacia-terrain", "acacia-cloth"])
            .unwrap();

    let features = runtime_cargo_features_for_build(&packages, true, TargetPlatform::Linux);

    assert!(features.contains(&"internal-server-terrain".to_string()));
    assert!(features.contains(&"internal-server-cloth".to_string()));
    assert!(features.contains(&"acacia-physics3d".to_string()));
    assert!(!features.contains(&"acacia-render".to_string()));
    assert!(!features.contains(&"acacia-render3d".to_string()));
    assert!(!features.contains(&"acacia-terrain".to_string()));
    assert!(!features.contains(&"acacia-cloth".to_string()));
}

#[test]
fn desktop_runtime_features_keep_client_packages() {
    let packages = acacia_engine_packages::resolve_engine_packages([
        "acacia-render2d",
        "acacia-ui",
        "acacia-audio",
    ])
    .unwrap();

    let features = runtime_cargo_features_for_build(&packages, false, TargetPlatform::Linux);

    assert!(!features.contains(&"server".to_string()));
    assert!(features.contains(&"acacia-render".to_string()));
    assert!(features.contains(&"acacia-window".to_string()));
    assert!(features.contains(&"acacia-render2d".to_string()));
    assert!(features.contains(&"acacia-ui".to_string()));
    assert!(features.contains(&"acacia-audio".to_string()));
}

fn assert_managed_defines_match_native_runtime_packages(
    packages: &acacia_engine_packages::ResolvedEnginePackages,
    headless: bool,
) {
    let runtime_features =
        runtime_cargo_features_for_build(packages, headless, TargetPlatform::Linux);
    let managed_defines = managed_engine_package_defines_for_build(packages, headless);
    let managed_defines = managed_defines
        .split(';')
        .collect::<std::collections::HashSet<_>>();

    assert!(managed_defines.contains("ACACIA_ENGINE_PACKAGE_FILTERED"));
    for package in packages.enabled() {
        let package_features = acacia_engine_packages::runtime_cargo_features_for_package(package);
        if package_features.len() != 1 {
            continue;
        }
        let native_enabled = runtime_features.contains(&package_features[0].to_string());
        let managed_define = acacia_engine_packages::managed_engine_package_define(package);
        assert_eq!(
            managed_defines.contains(managed_define.as_str()),
            native_enabled,
            "managed define parity mismatch for {package}: features={runtime_features:?}, defines={managed_defines:?}"
        );
    }
}

#[test]
fn headless_managed_defines_match_native_runtime_package_filter() {
    let packages = acacia_engine_packages::resolve_engine_packages([
        "acacia-ui",
        "acacia-audio",
        "acacia-physics2d",
        "acacia-net",
    ])
    .unwrap();

    assert_managed_defines_match_native_runtime_packages(&packages, true);
    let defines = managed_engine_package_defines_for_build(&packages, true);
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_CORE"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_NET"));
    assert!(!defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_INPUT"));
    assert!(!defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDER"));
    assert!(!defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW"));
    assert!(!defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_UI"));
    assert!(!defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_AUDIO"));
}

#[test]
fn desktop_managed_defines_match_native_runtime_package_filter() {
    let packages = acacia_engine_packages::resolve_engine_packages([
        "acacia-ui",
        "acacia-audio",
        "acacia-physics2d",
        "acacia-net",
    ])
    .unwrap();

    assert_managed_defines_match_native_runtime_packages(&packages, false);
    let defines = managed_engine_package_defines_for_build(&packages, false);
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_UI"));
}

#[test]
fn step4_compile_runtime_artifact_path() {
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

    let ctx = BuildContext::new(dir.path(), BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let runtime_base = ctx.build_dir.join("runtime");
    let expected_artifact = runtime_base.join("x86_64-unknown-linux-gnu").join("debug");
    assert_eq!(
        expected_artifact,
        runtime_base.join(ctx.target.rust_target()).join("debug"),
    );

    let ctx = BuildContext::new(dir.path(), BuildProfile::Release, TargetPlatform::MacOS).unwrap();
    let runtime_base = ctx.build_dir.join("runtime");
    let expected_artifact = runtime_base.join("aarch64-apple-darwin").join("release");
    assert_eq!(
        expected_artifact,
        runtime_base.join(ctx.target.rust_target()).join("release"),
    );
}

#[test]
fn metadata_extraction_failure_preserves_the_last_complete_five_artifact_set() {
    let dir = tempfile::tempdir().unwrap();
    let rust_output = dir.path().join("rust");
    let binary_output = dir.path().join("binary");
    std::fs::create_dir_all(&rust_output).unwrap();
    std::fs::create_dir_all(&binary_output).unwrap();
    let artifacts = [
        rust_output.join("script_fields.rs"),
        binary_output.join("field_map.bin"),
        binary_output.join("behavior_manifest.json"),
        binary_output.join("data_manifest.json"),
        binary_output.join("descriptor_manifest.json"),
    ];
    for (index, artifact) in artifacts.iter().enumerate() {
        std::fs::write(artifact, format!("old-{index}")).unwrap();
    }
    let before = artifacts
        .iter()
        .map(std::fs::read)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();

    let weaver = dir.path().join("Acacia.Weaver.dll");
    let assembly_list = dir.path().join("assemblies.txt");
    std::fs::write(&weaver, b"placeholder").unwrap();
    std::fs::write(
        &assembly_list,
        dir.path().join("missing.dll").display().to_string(),
    )
    .unwrap();

    assert!(managed_metadata::emit_script_metadata(
        &weaver,
        &[assembly_list],
        &rust_output,
        &binary_output,
    )
    .is_err());
    let after = artifacts
        .iter()
        .map(std::fs::read)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(after, before);
}

#[test]
fn host_runtime_snapshots_isolate_client_and_server_artifacts() {
    let dir = tempfile::tempdir().unwrap();
    let cargo_artifacts = dir.path().join("target/debug");
    let client_snapshot = dir.path().join("client/runtime");
    let server_snapshot = dir.path().join("server/runtime");
    std::fs::create_dir_all(&cargo_artifacts).unwrap();

    let shared_runtime = cargo_artifacts.join("acacia-runtime");
    std::fs::write(&shared_runtime, b"client-runtime").unwrap();
    let client =
        snapshot_host_runtime_artifact(TargetPlatform::Linux, &cargo_artifacts, &client_snapshot)
            .unwrap();

    std::fs::write(&shared_runtime, b"server-runtime").unwrap();
    let server =
        snapshot_host_runtime_artifact(TargetPlatform::Linux, &cargo_artifacts, &server_snapshot)
            .unwrap();

    assert_eq!(std::fs::read(client).unwrap(), b"client-runtime");
    assert_eq!(std::fs::read(server).unwrap(), b"server-runtime");
}

#[test]
fn host_runtime_build_lock_covers_the_shared_profile_artifact() {
    let dir = tempfile::tempdir().unwrap();
    let first = acquire_host_runtime_build_lock(dir.path(), "debug").unwrap();
    let second = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.path().join(".acacia-runtime-debug.lock"))
        .unwrap();

    assert!(second.try_lock().is_err());
    drop(first);
    second.try_lock().unwrap();
}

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

    let ctx =
        BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Android).unwrap();
    let runtime_dir = ctx.build_dir.join("runtime");
    let scripts_dir = ctx.build_dir.join("scripts-native");
    std::fs::create_dir_all(&runtime_dir).unwrap();
    std::fs::create_dir_all(&scripts_dir).unwrap();
    std::fs::create_dir_all(ctx.build_dir.join("data")).unwrap();
    std::fs::write(runtime_dir.join("libacacia_runtime.so"), "fake-runtime").unwrap();
    std::fs::write(ctx.build_dir.join("data/catalog.bin"), "fake-catalog").unwrap();
    std::fs::write(scripts_dir.join("field_map.bin"), "fake-field-map").unwrap();
    std::fs::write(
        scripts_dir.join("behavior_manifest.json"),
        "fake-behavior-manifest",
    )
    .unwrap();

    let linked_dir = step_link(&ctx, &runtime_dir, &scripts_dir).unwrap();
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

    let ctx = BuildContext::new_server(project_dir, BuildProfile::Release, TargetPlatform::Linux)
        .unwrap();
    let runtime_dir = ctx.build_dir.join("runtime");
    let scripts_dir = ctx.build_dir.join("scripts-native");
    std::fs::create_dir_all(&runtime_dir).unwrap();
    std::fs::create_dir_all(&scripts_dir).unwrap();
    std::fs::write(runtime_dir.join("acacia-runtime"), "fake-runtime").unwrap();

    let linked_dir = step_link(&ctx, &runtime_dir, &scripts_dir).unwrap();
    assert!(linked_dir.join("testServer").exists());
    assert!(!linked_dir.join("test").exists());
    assert_eq!(
        ctx.linked_executable_path().unwrap(),
        linked_dir.join("testServer")
    );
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
    let ctx = BuildContext::new_server(project_dir, BuildProfile::Release, TargetPlatform::Linux)
        .unwrap();
    let runtime_dir = ctx.build_dir.join("runtime");
    let scripts_dir = ctx.build_dir.join("scripts-native");
    std::fs::create_dir_all(&runtime_dir).unwrap();
    std::fs::create_dir_all(&scripts_dir).unwrap();
    let runtime = runtime_dir.join("acacia-runtime");
    std::fs::write(&runtime, "last-good-runtime").unwrap();
    let linked_dir = step_link(&ctx, &runtime_dir, &scripts_dir).unwrap();
    std::fs::remove_file(runtime).unwrap();

    assert!(step_link(&ctx, &runtime_dir, &scripts_dir).is_err());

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

    let ctx = BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Ios).unwrap();
    let runtime_dir = ctx.build_dir.join("runtime");
    let scripts_dir = ctx.build_dir.join("scripts-native");
    std::fs::create_dir_all(&runtime_dir).unwrap();
    std::fs::create_dir_all(&scripts_dir).unwrap();
    std::fs::write(runtime_dir.join("libacacia_runtime.a"), "fake-runtime").unwrap();

    let linked_dir = step_link(&ctx, &runtime_dir, &scripts_dir).unwrap();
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

    prune_non_runtime_script_artifacts(scripts_dir).unwrap();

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
    assert!(scripts_dir.join("field_map.bin").exists());
    assert!(scripts_dir.join("behavior_manifest.json").exists());
    assert!(!scripts_dir.join("script_fields.rs").exists());
    assert!(!scripts_dir.join("data_manifest.json").exists());
    assert!(!scripts_dir.join("descriptor_manifest.json").exists());
    assert!(scripts_dir
        .join("Acacia.SourceGeneratorRuntime.dll")
        .exists());
}

#[test]
fn prune_rejects_an_unpaired_runtime_metadata_artifact() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("field_map.bin"), "field-map").unwrap();

    let error = prune_non_runtime_script_artifacts(dir.path()).unwrap_err();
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

    let ctx = BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::MacOS).unwrap();
    let linked_dir = ctx.build_dir.join("linked");
    std::fs::create_dir_all(&linked_dir).unwrap();
    std::fs::write(linked_dir.join("my-game"), "fake-executable").unwrap();

    let bundle_dir = step_bundle(&ctx, &linked_dir).unwrap();
    assert!(bundle_dir.exists());
    assert!(bundle_dir
        .join("my-game.app/Contents/MacOS/my-game")
        .exists());
    assert!(bundle_dir.join("my-game.app/Contents/Info.plist").exists());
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

    let ctx = BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Linux).unwrap();
    let linked_dir = ctx.build_dir.join("linked");
    std::fs::create_dir_all(&linked_dir).unwrap();
    std::fs::write(linked_dir.join("my-game"), "fake-executable").unwrap();

    let bundle_dir = step_bundle(&ctx, &linked_dir).unwrap();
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

    let ctx = BuildContext::new_server(project_dir, BuildProfile::Release, TargetPlatform::Linux)
        .unwrap();
    let linked_dir = ctx.build_dir.join("linked");
    std::fs::create_dir_all(&linked_dir).unwrap();
    std::fs::write(linked_dir.join("my-gameServer"), "fake-executable").unwrap();

    let bundle_dir = step_bundle(&ctx, &linked_dir).unwrap();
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

    let ctx =
        BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Android).unwrap();
    let linked_dir = ctx.build_dir.join("linked");
    std::fs::create_dir_all(&linked_dir).unwrap();
    std::fs::write(linked_dir.join("libacacia_runtime.so"), "fake-runtime").unwrap();

    let bundle_dir = step_bundle(&ctx, &linked_dir).unwrap();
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

    let ctx = BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Ios).unwrap();
    let linked_dir = ctx.build_dir.join("linked");
    std::fs::create_dir_all(&linked_dir).unwrap();
    std::fs::write(linked_dir.join("libacacia_runtime.a"), "fake-runtime").unwrap();

    let bundle_dir = step_bundle(&ctx, &linked_dir).unwrap();
    assert!(bundle_dir
        .join("my-game-ios/Libraries/libacacia_runtime.a")
        .exists());
    assert!(bundle_dir.join("my-game-ios/Sources/main.m").exists());
    assert!(bundle_dir.join("my-game-ios/App/Info.plist").exists());
    assert!(bundle_dir
        .join("my-game-ios/my-game.xcodeproj/project.pbxproj")
        .exists());
}

#[test]
fn ios_bundle_xcode_project_generation_is_split_from_staging() {
    let ios_src = include_str!("../bundle/ios.rs");
    let xcode_src = include_str!("../bundle/ios/xcode.rs");

    assert!(
        ios_src.contains("#[path = \"ios/xcode.rs\"]\nmod xcode;"),
        "iOS bundle staging must load Xcode project generation through a focused module"
    );
    assert!(
        ios_src.contains("xcode::ios_pbxproj("),
        "iOS bundle staging must delegate pbxproj generation"
    );
    assert!(
        !ios_src.contains("fn ios_pbxproj("),
        "iOS bundle staging must not own the pbxproj template"
    );
    assert!(
        xcode_src.contains("pub(super) fn ios_pbxproj("),
        "Xcode project module must own pbxproj generation"
    );
    for marker in ["PBXProject", "OTHER_LDFLAGS", "PRODUCT_BUNDLE_IDENTIFIER"] {
        assert!(
            xcode_src.contains(marker),
            "Xcode project module must own pbxproj marker `{marker}`"
        );
    }
}

fn write_registry_toml(entries: &[(AssetId, &str)]) -> String {
    let mut s = String::new();
    for (id, path) in entries {
        s.push_str(&format!("[[assets]]\nid = \"{id}\"\npath = \"{path}\"\n\n",));
    }
    s
}

#[test]
fn pack_content_groups_writes_group_files() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    let id_a = AssetId::new();
    let id_b = AssetId::new();

    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[assets.labels]
ui = ["{id_a}"]
common = ["{id_a}", "{id_b}"]

[assets.content_groups.core]
labels = ["ui", "common"]
always_loaded = true
compression = "lz4"
"#,
        ),
    )
    .unwrap();

    std::fs::create_dir_all(project_dir.join("assets")).unwrap();

    let cache_dir = project_dir.join(".acacia-cache");
    std::fs::create_dir_all(&cache_dir).unwrap();
    std::fs::write(cache_dir.join(format!("{id_a}.bin")), b"asset-a-data").unwrap();
    std::fs::write(cache_dir.join(format!("{id_b}.bin")), b"asset-b-data").unwrap();

    let registry_toml =
        write_registry_toml(&[(id_a, "textures/ui_button.png"), (id_b, "audio/click.wav")]);
    std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_pack_content_groups(&ctx).unwrap();

    let group_file = ctx.build_dir.join("data/groups/core.group");
    assert!(group_file.exists(), "group file should exist");

    let group_data = std::fs::read(&group_file).unwrap();
    assert_eq!(&group_data[..4], b"AGRP", "magic bytes should be AGRP");

    let version = u32::from_le_bytes(group_data[4..8].try_into().unwrap());
    assert_eq!(version, 1, "version should be 1");

    let asset_count = u32::from_le_bytes(group_data[8..12].try_into().unwrap());
    assert_eq!(asset_count, 2, "should contain 2 assets");

    let compression_byte = group_data[12];
    assert_eq!(compression_byte, 1, "compression byte 1 = lz4");
}

#[test]
fn pack_content_groups_default_group_for_unassigned() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    let id_assigned = AssetId::new();
    let id_unassigned = AssetId::new();

    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[assets.labels]
core_label = ["{id_assigned}"]

[assets.content_groups.core]
labels = ["core_label"]
always_loaded = true
compression = ""
"#,
        ),
    )
    .unwrap();

    std::fs::create_dir_all(project_dir.join("assets")).unwrap();

    let cache_dir = project_dir.join(".acacia-cache");
    std::fs::create_dir_all(&cache_dir).unwrap();
    std::fs::write(cache_dir.join(format!("{id_assigned}.bin")), b"assigned").unwrap();
    std::fs::write(
        cache_dir.join(format!("{id_unassigned}.bin")),
        b"unassigned",
    )
    .unwrap();

    let registry_toml = write_registry_toml(&[
        (id_assigned, "meshes/hero.glb"),
        (id_unassigned, "textures/grass.png"),
    ]);
    std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_pack_content_groups(&ctx).unwrap();

    assert!(
        ctx.build_dir.join("data/groups/core.group").exists(),
        "core group should exist"
    );
    assert!(
        ctx.build_dir.join("data/groups/default.group").exists(),
        "default group should exist for unassigned assets"
    );
}

#[test]
fn generate_catalog_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    let id_a = AssetId::new();
    let id_b = AssetId::new();

    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[assets.labels]
ui = ["{id_a}", "{id_b}"]

[assets.content_groups.core]
labels = ["ui"]
always_loaded = true
compression = ""
"#,
        ),
    )
    .unwrap();

    std::fs::create_dir_all(project_dir.join("assets")).unwrap();

    let cache_dir = project_dir.join(".acacia-cache");
    std::fs::create_dir_all(&cache_dir).unwrap();
    std::fs::write(cache_dir.join(format!("{id_a}.bin")), b"data-a-contents").unwrap();
    std::fs::write(cache_dir.join(format!("{id_b}.bin")), b"data-b-contents").unwrap();

    let registry_toml =
        write_registry_toml(&[(id_a, "textures/button.png"), (id_b, "audio/click.wav")]);
    std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_pack_content_groups(&ctx).unwrap();
    step_generate_catalog(&ctx).unwrap();

    let catalog_path = ctx.build_dir.join("data/catalog.bin");
    assert!(catalog_path.exists(), "catalog.bin should exist");

    let catalog_bytes = std::fs::read(&catalog_path).unwrap();
    let catalog = BinaryCatalog::from_bytes(&catalog_bytes).expect("should parse catalog");

    let entry_a = catalog.resolve_id(id_a).expect("should find asset A");
    assert_eq!(entry_a.type_name, "Texture");
    assert_eq!(entry_a.keys, vec!["textures/button.png"]);
    assert!(entry_a.labels.contains(&"ui".to_string()));

    let entry_b = catalog.resolve_id(id_b).expect("should find asset B");
    assert_eq!(entry_b.type_name, "AudioClip");
    assert_eq!(entry_b.keys, vec!["audio/click.wav"]);

    let toml_path = ctx.build_dir.join("data/catalog.toml");
    assert!(
        toml_path.exists(),
        "catalog.toml should exist for Dev builds"
    );
}

#[test]
fn generate_catalog_no_toml_in_release() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    let id = AssetId::new();

    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[assets.labels]
all = ["{id}"]

[assets.content_groups.main]
labels = ["all"]
compression = ""
"#,
        ),
    )
    .unwrap();

    std::fs::create_dir_all(project_dir.join("assets")).unwrap();

    let cache_dir = project_dir.join(".acacia-cache");
    std::fs::create_dir_all(&cache_dir).unwrap();
    std::fs::write(cache_dir.join(format!("{id}.bin")), b"data").unwrap();

    let registry_toml = write_registry_toml(&[(id, "models/hero.glb")]);
    std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Linux).unwrap();
    step_pack_content_groups(&ctx).unwrap();
    step_generate_catalog(&ctx).unwrap();

    assert!(ctx.build_dir.join("data/catalog.bin").exists());
    assert!(
        !ctx.build_dir.join("data/catalog.toml").exists(),
        "catalog.toml should NOT exist for Release builds"
    );
}

/// Release builds must emit a `catalog.bin` whose group descriptors list
/// the on-disk `.group` files, because the web loader fetches the group
/// blobs by reading those filenames out of `catalog.bin`. If this
/// regresses (e.g. groups disappear from `catalog.bin` in release, or the
/// release catalog stops being emitted at all), the browser loader boots
/// with no playable content.
#[test]
fn generate_catalog_release_bin_lists_group_files() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    let id = AssetId::new();

    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[assets.labels]
all = ["{id}"]

[assets.content_groups.main]
labels = ["all"]
compression = ""
"#,
        ),
    )
    .unwrap();

    std::fs::create_dir_all(project_dir.join("assets")).unwrap();

    let cache_dir = project_dir.join(".acacia-cache");
    std::fs::create_dir_all(&cache_dir).unwrap();
    std::fs::write(cache_dir.join(format!("{id}.bin")), b"data").unwrap();

    let registry_toml = write_registry_toml(&[(id, "models/hero.glb")]);
    std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Linux).unwrap();
    step_pack_content_groups(&ctx).unwrap();
    step_generate_catalog(&ctx).unwrap();

    let catalog_path = ctx.build_dir.join("data/catalog.bin");
    let catalog_bytes = std::fs::read(&catalog_path).expect("catalog.bin should exist");
    let catalog = BinaryCatalog::from_bytes(&catalog_bytes).expect("catalog.bin should decode");

    let entry = catalog.resolve_id(id).expect("asset should be cataloged");
    let group = catalog
        .group_descriptor(entry.content_group)
        .expect("group descriptor should be present");
    assert!(
        group.file.ends_with(".group"),
        "group file should be a .group blob, got {:?}",
        group.file
    );
    assert!(
        ctx.build_dir.join("data").join(&group.file).exists(),
        "group blob {} should exist on disk for the loader to fetch",
        group.file
    );
}

#[test]
fn pack_content_groups_empty_project() {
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

    std::fs::create_dir_all(project_dir.join("assets")).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_pack_content_groups(&ctx).unwrap();
    step_generate_catalog(&ctx).unwrap();

    let staging_path = ctx.build_dir.join("data/.catalog_staging/staging.toml");
    assert!(
        !staging_path.exists(),
        "staging should be cleaned up after catalog generation"
    );
}

#[test]
fn type_name_from_path_covers_extensions() {
    assert_eq!(type_name_from_path("hero.png"), "Texture");
    assert_eq!(type_name_from_path("hero.jpg"), "Texture");
    assert_eq!(type_name_from_path("hero.webp"), "Texture");
    assert_eq!(type_name_from_path("hero.tiff"), "Texture");
    assert_eq!(type_name_from_path("hero.glb"), "Model");
    assert_eq!(type_name_from_path("hero.gltf"), "Model");
    assert_eq!(type_name_from_path("hero.obj"), "Model");
    assert_eq!(type_name_from_path("hero.fbx"), "Model");
    assert_eq!(type_name_from_path("click.wav"), "AudioClip");
    assert_eq!(type_name_from_path("click.ogg"), "AudioClip");
    assert_eq!(type_name_from_path("face.acmorph"), "MorphTargetData");
    assert_eq!(type_name_from_path("main.acacia"), "Node");
    assert_eq!(type_name_from_path("data.json"), "TextAsset");
    assert_eq!(type_name_from_path("project.acaciadata"), "BinaryAsset");
    assert_eq!(type_name_from_path("unknown.xyz"), "BinaryAsset");
}

#[test]
fn acaciadata_type_name_from_registry_or_header() {
    use std::path::Path;

    // No explicit type_name and no readable header -> error.
    let err = type_name_for_registry_entry(
        "project.acaciadata",
        None,
        Path::new("/nonexistent.acaciadata"),
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("type_name"), "error: {err}");

    // An explicit registry type_name wins (no file read needed).
    assert_eq!(
        type_name_for_registry_entry(
            "project.acaciadata",
            Some("RenderSettings"),
            Path::new("/x")
        )
        .unwrap(),
        "RenderSettings"
    );

    // With no explicit type_name, derive it from the `.acaciadata` header
    // (the source of truth) rather than failing the build.
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("renderer.acaciadata");
    std::fs::write(&file, "type = \"AcaciaRenderer3DAsset\"\nx = 1\n").unwrap();
    assert_eq!(
        type_name_for_registry_entry("assets/renderer.acaciadata", None, &file).unwrap(),
        "AcaciaRenderer3DAsset"
    );
}

#[test]
fn parse_compression_variants() {
    assert_eq!(parse_compression("core", "lz4").unwrap(), Compression::Lz4);
    assert_eq!(parse_compression("core", "LZ4").unwrap(), Compression::Lz4);
    assert_eq!(
        parse_compression("core", "zstd").unwrap(),
        Compression::Zstd
    );
    assert_eq!(
        parse_compression("core", "Zstd").unwrap(),
        Compression::Zstd
    );
    assert_eq!(
        parse_compression("core", "none").unwrap(),
        Compression::None
    );
    assert_eq!(parse_compression("core", "").unwrap(), Compression::Lz4);
    assert!(parse_compression("core", "invalid").is_err());
}

#[test]
fn pack_content_groups_rejects_invalid_compression() {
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

[assets.content_groups.core]
labels = []
compression = "brotli"
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let err = step_pack_content_groups(&ctx).unwrap_err().to_string();
    assert!(err.contains("invalid compression"), "error: {err}");
}

#[test]
fn pack_content_groups_rejects_labeled_asset_missing_registry_entry() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    let id = AssetId::new();

    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[assets.labels]
core = ["{id}"]

[assets.content_groups.core]
labels = ["core"]
compression = "lz4"
"#
        ),
    )
    .unwrap();
    let cache_dir = project_dir.join(".acacia-cache");
    std::fs::create_dir_all(&cache_dir).unwrap();
    std::fs::write(cache_dir.join(format!("{id}.bin")), b"data").unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let err = step_pack_content_groups(&ctx).unwrap_err().to_string();
    assert!(err.contains("assets.registry"), "error: {err}");
}

#[test]
fn merge_package_assets_rejects_exported_assets_without_registry() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path().join("project");
    let package_dir = dir.path().join("pixel-fx");
    std::fs::create_dir_all(&project_dir).unwrap();
    std::fs::create_dir_all(&package_dir).unwrap();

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
    std::fs::write(
        package_dir.join("package.toml"),
        r#"
[package]
name = "pixel-fx"
version = "0.1.0"

[exports]
assets = ["assets/**"]
"#,
    )
    .unwrap();

    let mut ctx =
        BuildContext::new(&project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    ctx.package_dirs
        .push(("pixel-fx".to_string(), package_dir.clone()));

    let err = step_merge_package_assets(&ctx).unwrap_err().to_string();
    assert!(err.contains("assets.registry"), "error: {err}");
}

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
    let runtime_build = include_str!("../../../acacia-runtime/build.rs");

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
            "[[assets]]\nid = \"{subasset_id}\"\npath = \"assets/hero.glb#node.acacia\"\ntype_name = \"Node\"\n"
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

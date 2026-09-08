#[test]
fn web_asset_manifest_binds_every_staged_file_in_canonical_order() {
    let dir = tempfile::tempdir().unwrap();
    let staged: &[(&str, &[u8])] = &[
        ("index.html", b"index"),
        ("main.js", b"boot"),
        ("pkg/acacia_runtime.js", b"runtime"),
    ];
    for (relative, bytes) in staged {
        let path = dir.path().join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    write_web_asset_manifest(dir.path()).unwrap();

    let bytes = std::fs::read(dir.path().join("asset-manifest.json")).unwrap();
    let manifest: WebAssetManifest = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(bytes, serde_json::to_vec(&manifest).unwrap());
    assert_eq!(manifest.schema, "acacia-web-asset-manifest");
    assert_eq!(manifest.version, 1);
    let expected = staged
        .iter()
        .map(|(path, contents)| WebAssetManifestEntry {
            path: (*path).to_string(),
            byte_length: contents.len() as u64,
            digest: format!("sha256:{}", acacia_asset::hash_bytes(contents)),
        })
        .collect::<Vec<_>>();
    assert_eq!(manifest.files, expected);
    assert!(manifest
        .files
        .windows(2)
        .all(|pair| pair[0].path < pair[1].path));
    assert!(manifest
        .files
        .iter()
        .any(|entry| entry.path == "pkg/acacia_runtime.js"));
    for entry in &manifest.files {
        let digest = entry.digest.strip_prefix("sha256:").unwrap();
        assert_eq!(digest.len(), 64);
        assert!(digest.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)));
    }
}

#[test]
fn web_bundle_browser_policy_adopts_viewport() {
    let dir = tempfile::tempdir().unwrap();
    let config = PlayerConfig {
        web_canvas_resize_policy: WebCanvasResizePolicy::Browser,
        ..PlayerConfig::default()
    };

    write_web_bundle_files(dir.path(), "web-game", &config, false).unwrap();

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
        acacia_engine_packages::managed_engine_package_define("acacia-rendering2d"),
        "ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D"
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
        .contains("#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING"));
}

#[test]
fn package_script_projects_join_the_single_entry_build_graph() {
    let build_src = include_str!("../../build.rs");
    let managed_src = include_str!("../../build/managed.rs");
    let managed_packages_src = include_str!("../../build/managed_packages.rs");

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
    let packages_src = include_str!("../../build/packages.rs");
    let package_dependencies_src = include_str!("../../build/package_dependencies.rs");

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
    let managed_src = include_str!("../../build/managed.rs");
    let coreclr_src = include_str!("../../build/managed_coreclr.rs");
    let msbuild_src = include_str!("../../build/managed_msbuild.rs");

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
    let orchestrator_src = include_str!("../../build/content_groups.rs");
    let assets_src = include_str!("../../build/content_group_assets.rs");
    let format_src = include_str!("../../build/content_group_format.rs");

    for module in ["mod content_group_assets;", "mod content_group_format;"] {
        assert!(
            build_src.contains(module),
            "build module graph must declare `{module}`"
        );
    }
    assert!(
        assets_src.contains("struct ImportOutputIndex"),
        "content_group_assets must own manifest output lookup"
    );
    assert!(
        !orchestrator_src.contains("struct ImportOutputIndex"),
        "content_groups orchestrator must not own manifest output lookup"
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
    let managed_src = include_str!("../../build/managed.rs");
    let web_managed_src = include_str!("../../build/web_managed.rs");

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
    let web_managed_src = include_str!("../../build/web_managed.rs");
    let web_bridge_src = include_str!("../../build/web_bridge.rs");
    let web_boot_src = include_str!("../../build/web_boot.rs");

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

fn expected_browser_export_signatures() -> std::collections::BTreeMap<String, String> {
    [
        (
            "BrowserManagedVersion",
            "public static int BrowserManagedVersion()",
        ),
        (
            "BrowserInitializeForAcaciaHost",
            "public static int BrowserInitializeForAcaciaHost()",
        ),
        (
            "BrowserDispatchPacket",
            "public static int BrowserDispatchPacket(int packetPtr, int packetLen)",
        ),
        (
            "BrowserPlayEnter",
            "public static int BrowserPlayEnter(int bufPtr, int bufLen, int outBufPtrPtr, int outBufLenPtr)",
        ),
        (
            "BrowserPlayBeginGeneration",
            "public static int BrowserPlayBeginGeneration()",
        ),
        (
            "BrowserPlayBeginExit",
            "public static int BrowserPlayBeginExit()",
        ),
        ("BrowserPlayExit", "public static int BrowserPlayExit()"),
        (
            "BrowserPlayFree",
            "public static void BrowserPlayFree(int ptr)",
        ),
        (
            "BrowserDataLoad",
            "public static int BrowserDataLoad(int assetIdPtr, int assetIdLen, [JSMarshalAs<JSType.BigInt>] long typeId, int payloadPtr, int payloadLen)",
        ),
        (
            "BrowserDataEvict",
            "public static int BrowserDataEvict(int assetIdPtr, int assetIdLen)",
        ),
        (
            "BrowserDataReload",
            "public static int BrowserDataReload(int assetIdPtr, int assetIdLen, int payloadPtr, int payloadLen)",
        ),
    ]
    .into_iter()
    .map(|(name, signature)| (name.to_owned(), signature.to_owned()))
    .collect()
}

fn csharp_jsexport_signatures(generated: &str) -> std::collections::BTreeMap<String, String> {
    let mut signatures = std::collections::BTreeMap::new();
    let mut lines = generated.lines();
    while let Some(line) = lines.next() {
        if line.trim() != "[JSExport]" {
            continue;
        }
        let declaration = lines
            .next()
            .expect("every [JSExport] attribute must be followed by a method signature");
        let signature = declaration
            .trim()
            .split_once(" =>")
            .map_or_else(|| declaration.trim(), |(signature, _)| signature);
        let head = signature
            .split_once('(')
            .expect("a [JSExport] method signature must open a parameter list")
            .0;
        let name = head
            .rsplit_once(' ')
            .expect("a [JSExport] method signature must name a method")
            .1;
        assert!(
            signatures
                .insert(name.to_owned(), signature.to_owned())
                .is_none(),
            "generated C# declares duplicate [JSExport] method {name}"
        );
    }
    signatures
}

fn js_resolved_managed_export_names(generated: &str) -> std::collections::BTreeSet<String> {
    let body = generated
        .split_once("function resolveManagedExports(")
        .expect("web bridge JS must define resolveManagedExports")
        .1;
    let list = body
        .split_once("const names = [")
        .expect("resolveManagedExports must declare its managed export name list")
        .1
        .split_once("];")
        .expect("the managed export name list must terminate")
        .0;
    let list = list.trim();
    let list = list.strip_suffix(',').unwrap_or(list);
    let mut names = std::collections::BTreeSet::new();
    for entry in list.split(',') {
        let entry = entry.trim();
        let name = entry
            .strip_prefix('"')
            .and_then(|entry| entry.strip_suffix('"'))
            .expect("every managed export list entry must be a quoted name");
        assert!(
            names.insert(name.to_owned()),
            "browser bridge JS resolves duplicate managed export {name}"
        );
    }
    names
}

#[test]
fn web_browser_exports_match_the_independent_inventory_and_signatures() {
    let model = acacia_bindgen::ApiModel::load_str(
        r#"
        [[types]]
        name = "i32"
        kind = "primitive"
    "#,
    )
    .unwrap();
    let generated_js = acacia_bindgen::emit_web_bridge::emit_web_bridge_js(&model);
    let js_names = js_resolved_managed_export_names(&generated_js);
    let csharp_signatures = csharp_jsexport_signatures(&emit_web_browser_exports_cs());
    let expected = expected_browser_export_signatures();
    let expected_names = expected.keys().cloned().collect();

    assert_eq!(
        js_names, expected_names,
        "browser bridge JS must resolve exactly the independently specified managed exports"
    );
    assert_eq!(
        csharp_signatures, expected,
        "generated C# must declare the exact browser export signatures and marshalling contract"
    );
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

    write_web_bundle_files(dir.path(), "web-game", &config, false).unwrap();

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

    write_web_bundle_files(dir.path(), "web-game", &config, false).unwrap();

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
fn missing_assets_directory_writes_the_target_manifest() {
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
    step_import(&ctx).unwrap();
    let target = ctx.import_target().unwrap();
    let store = acacia_asset::ProjectImportStore::open(project_dir).unwrap();
    let manifest = store
        .manifest(&target)
        .expect("the selected target manifest must exist");
    assert!(manifest.is_empty());
}

include!("project_web_worklet_tests.rs");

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
    let config = PlayerSettings {
        web_canvas_resize_policy: WebCanvasResizePolicy::Browser,
        ..PlayerSettings::default()
    };

    write_web_bundle_files(dir.path(), "web-game", &config, false, false).unwrap();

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
        acacia_scripting_build::msbuild_property_arg(
            "AcaciaEnginePackageDefines",
            "ACACIA_ENGINE_PACKAGE_ACACIA_UI;ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW;ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D"
        ),
        "-p:AcaciaEnginePackageDefines=ACACIA_ENGINE_PACKAGE_ACACIA_UI%3BACACIA_ENGINE_PACKAGE_ACACIA_WINDOW%3BACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D"
    );
}

fn context_with_script_package(project: &Path, target: TargetPlatform) -> (BuildContext, PathBuf) {
    std::fs::write(
        project.join("acacia.toml"),
        "[project]\nname = \"package-scripts\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let package = project.join("packages/pixel-fx");
    std::fs::create_dir_all(package.join("scripts")).unwrap();
    std::fs::create_dir_all(package.join("dotnet/PixelFx")).unwrap();
    std::fs::write(
        package.join("package.toml"),
        "[package]\nname = \"pixel-fx\"\nversion = \"0.1.0\"\n[exports]\nscripts = [\"scripts/*.cs\"]\n",
    )
    .unwrap();
    std::fs::write(package.join("scripts/Spin.cs"), "class Spin {}").unwrap();
    let csproj = package.join("dotnet/PixelFx/PixelFx.csproj");
    std::fs::write(&csproj, "<Project />").unwrap();
    let mut ctx = BuildContext::new(project, BuildProfile::Dev, target, RuntimeRole::Client, None).unwrap();
    ctx.package_dirs.push(("pixel-fx".to_string(), package));
    (ctx, csproj.canonicalize().unwrap())
}

#[test]
fn package_script_projects_join_the_single_entry_build_graph() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, csproj) = context_with_script_package(dir.path(), TargetPlatform::Linux);
    let before = std::fs::read_dir(dir.path().join("packages/pixel-fx")).unwrap().count();

    let projects = managed_packages::resolve_package_script_projects(&ctx).unwrap();

    assert_eq!(projects, std::slice::from_ref(&csproj));
    assert_eq!(
        std::fs::read_dir(dir.path().join("packages/pixel-fx")).unwrap().count(),
        before,
        "resolving package script projects only names them; it builds nothing"
    );
    let engine = dir.path().join("Acacia.dll");
    let entry = dir.path().join("Game.csproj");
    let metadata = dir.path().join("assemblies.txt");
    let props = managed::ManagedSdkBuildProps {
        engine_assembly: &engine,
        entry_project: &entry,
        package_defines: "",
        package_script_projects: &projects,
        metadata_assembly_list: &metadata,
        editor_assembly: None,
        test_assemblies: None,
    }
    .property_pairs()
    .unwrap();
    assert_eq!(
        props
            .iter()
            .find(|(name, _)| name == "AcaciaPackageScriptProjects")
            .map(|(_, value)| value.as_str()),
        csproj.to_str(),
        "the entry build receives the resolved package project references"
    );
}

#[test]
fn only_a_script_build_given_the_editor_assembly_references_it() {
    let dir = tempfile::tempdir().unwrap();
    let engine = dir.path().join("Acacia.Engine.dll");
    let editor = dir.path().join("Acacia.Editor.dll");
    let entry = dir.path().join("Game.csproj");
    let metadata = dir.path().join("assemblies.txt");
    let editor_property = |editor_assembly: Option<&Path>| {
        managed::ManagedSdkBuildProps {
            engine_assembly: &engine,
            entry_project: &entry,
            package_defines: "",
            package_script_projects: &[],
            metadata_assembly_list: &metadata,
            editor_assembly,
            test_assemblies: None,
        }
        .property_pairs()
        .unwrap()
        .into_iter()
        .find(|(name, _)| name == "AcaciaEditorAssembly")
        .map(|(_, value)| value)
    };

    assert_eq!(editor_property(Some(&editor)).as_deref(), editor.to_str());
    assert_eq!(editor_property(None), None);
}

#[test]
fn web_builds_reject_package_script_exports() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, _) = context_with_script_package(dir.path(), TargetPlatform::Web);

    let error = managed_packages::ensure_web_has_no_package_script_exports(&ctx).unwrap_err();

    assert!(
        matches!(
            error,
            BuildError::ManagedBuild(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ManagedBuildError::WebPackageScriptExportsUnsupported { package }
                        if package == "pixel-fx"
                )
        ),
        "unexpected error: {error:?}"
    );
}

#[test]
fn web_browser_exports_bind_native_dispatch_after_async_initialization() {
    let generated = emit_web_browser_exports_cs(false);
    assert!(generated.contains("public static Task<string> BrowserGetEntryPoints()"));
    assert!(generated.contains("delegate* unmanaged<nint, uint, uint>)&ScriptBridge.DispatchPacket"));
    assert!(generated.contains("using Acacia.Engine.CompilerServices;"));
    assert!(generated.contains("&PlayModeRuntime.Enter"));
    assert!(generated.contains("&DataBridge.LoadDataAsset"));
    assert!(generated.contains("InitializeForAcaciaBrowserHostManaged()"));
    assert!(!generated.contains("Acacia.Testing"));
}

#[test]
fn web_bundle_project_policy_writes_fixed_canvas_size() {
    let dir = tempfile::tempdir().unwrap();
    let config = PlayerSettings {
        default_width: 800,
        default_height: 450,
        web_canvas_resize_policy: WebCanvasResizePolicy::Project,
        ..PlayerSettings::default()
    };

    write_web_bundle_files(dir.path(), "web-game", &config, false, false).unwrap();

    let html = std::fs::read_to_string(dir.path().join("index.html")).unwrap();
    assert!(html.contains("width: 800px;"));
    assert!(html.contains("height: 450px;"));
    assert!(html
        .contains(r#"<canvas id="acacia-canvas" tabindex="0" width="800" height="450"></canvas>"#));
}

#[test]
fn web_bundle_manual_policy_leaves_css_size_unset() {
    let dir = tempfile::tempdir().unwrap();
    let config = PlayerSettings {
        default_width: 640,
        default_height: 360,
        web_canvas_resize_policy: WebCanvasResizePolicy::Manual,
        ..PlayerSettings::default()
    };

    write_web_bundle_files(dir.path(), "web-game", &config, false, false).unwrap();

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
    std::fs::write(dir.path().join("dotnet.native.worker.mjs"), "worker-js").unwrap();
    std::fs::write(dir.path().join("dotnet.runtime.js"), "runtime-js").unwrap();
    std::fs::write(dir.path().join("dotnet.diagnostics.js"), "diagnostics-js").unwrap();
    std::fs::write(dir.path().join("GameAssembly.dll"), "assembly").unwrap();

    write_dotnet_boot_config(dir.path(), "GameAssembly", Some("abc123")).unwrap();

    let boot = std::fs::read_to_string(dir.path().join("dotnet.boot.js")).unwrap();
    assert!(boot.contains(r#"{ name: "dotnet.native.wasm?v=abc123" }"#));
    assert!(boot.contains(r#"{ name: "dotnet.native.js" }"#));
    assert!(boot.contains(r#"jsModuleWorker: [{ name: "dotnet.native.worker.mjs" }]"#));
    assert!(boot.contains(r#"{ name: "dotnet.runtime.js" }"#));
    assert!(boot.contains(r#"{ name: "dotnet.diagnostics.js" }"#));
    assert!(boot.contains(r#"{ name: "GameAssembly.dll" }"#));
    assert!(!boot.contains(r#"dotnet.native.js?v="#));
    assert!(!boot.contains(r#"dotnet.native.worker.mjs?v="#));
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

    let ctx = BuildContext::new(
        &project_dir,
        BuildProfile::Dev,
        TargetPlatform::Web,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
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

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Web,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let stale = ctx.paths.product_dir().join("data/scenes/stale.bin");
    std::fs::create_dir_all(stale.parent().unwrap()).unwrap();
    std::fs::write(&stale, b"stale").unwrap();

    reset_build_data_dir(&ctx).unwrap();

    assert!(!stale.exists());
    assert!(ctx.paths.product_dir().join("data").is_dir());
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

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_import(&ctx).unwrap();
    let target = ctx.import_target().unwrap();
    let store = acacia_asset::ProjectImportStore::open(project_dir).unwrap();
    let manifest = store
        .manifest(&target)
        .expect("the selected target manifest must exist");
    assert!(manifest.is_empty());
}

include!("project_web_worklet_tests.rs");

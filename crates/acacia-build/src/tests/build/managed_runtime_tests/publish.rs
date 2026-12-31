fn read_acacia_sdk_targets() -> String {
    let path = acacia_paths::engine_source_root().join("dotnet/Acacia/Sdk/Sdk/Sdk.targets");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
}

#[test]
fn browser_targets_scope_entry_only_app_properties_to_the_entry() {
    // Multi-assembly web builds run `dotnet publish <entry>` with app/exe-only
    // properties (OutputType=Exe, StartupObject) as globals; those propagate into
    // every ProjectReference build. Acacia.Sdk must (a) compile the entry-only
    // browser exports source only in the entry assembly, and (b) undefine the
    // exe-only properties for referenced projects so libraries build as libraries
    // rather than failing with "no Main".
    let targets = read_acacia_sdk_targets();

    assert!(
        targets.contains(concat!(
            "Condition=\"'$(AcaciaBrowser)' == 'true' ",
            "And '$(AcaciaEntryAssembly)' == 'true' ",
            "And '$(AcaciaBrowserExportsFile)' != ''\"",
        )),
        "browser exports must be gated on the entry assembly:\n{targets}"
    );
    assert!(
        targets.contains("<UndefineProperties>")
            && targets.contains("OutputType")
            && targets.contains("StartupObject"),
        "ProjectReferences must undefine OutputType/StartupObject for the browser build:\n{targets}"
    );
    assert!(!targets.contains("AllowUnsafeBlocks"));
}

#[test]
fn browser_targets_wire_the_rust_bridge_object_js_library_exports_and_managed_memory() {
    // The managed bridge installs its audio processor host at every managed
    // boot, and the host needs the managed WebAssembly.Memory. A build without
    // the audio worklet is not threaded, so Emscripten keeps the memory off the
    // module unless the bridge's items export it.
    let targets = read_acacia_sdk_targets();
    let object_group = targets
        .split("<ItemGroup ")
        .find(|group| group.contains("<NativeFileReference Include=\"$(AcaciaWebBridgeObject)\" />"))
        .unwrap_or_else(|| panic!("no bridge object item group:\n{targets}"));
    assert!(
        object_group.starts_with(
            "Condition=\"'$(AcaciaBrowser)' == 'true' And '$(AcaciaWebBridgeObject)' != ''\">"
        ),
        "{object_group}"
    );
    assert!(
        object_group.contains("<EmccExportedRuntimeMethod Include=\"wasmMemory\" />"),
        "{object_group}"
    );
    let js_lib_group = targets
        .split("<ItemGroup ")
        .find(|group| {
            group.contains("<LinkerArg Include=\"--js-library &quot;$(AcaciaWebBridgeJsLibrary)&quot;\" />")
        })
        .unwrap_or_else(|| panic!("no bridge JS library item group:\n{targets}"));
    assert!(
        js_lib_group.starts_with(
            "Condition=\"'$(AcaciaBrowser)' == 'true' And '$(AcaciaWebBridgeJsLibrary)' != ''\">"
        ),
        "{js_lib_group}"
    );
    let exports_group = targets
        .split("<ItemGroup ")
        .find(|group| group.contains("<EmccExportedFunction Include=\"$(AcaciaWebBridgeExports.Split('|'))\" />"))
        .unwrap_or_else(|| panic!("no bridge exports item group:\n{targets}"));
    assert!(
        exports_group.starts_with(
            "Condition=\"'$(AcaciaBrowser)' == 'true' And '$(AcaciaWebBridgeExports)' != ''\">"
        ),
        "{exports_group}"
    );
}

#[test]
fn browser_targets_name_the_browser_as_the_only_supported_platform() {
    // The platform analyzer reports a call to an API marked unsupported in a
    // browser, such as a game test that names Acacia.Testing's ScriptHarness,
    // only in a project whose SupportedPlatform items name the browser.
    let targets = read_acacia_sdk_targets();
    let group = targets
        .split("<ItemGroup ")
        .find(|group| group.contains("<SupportedPlatform Include=\"browser\" />"))
        .unwrap_or_else(|| panic!("no supported platform item group:\n{targets}"));
    assert!(group.starts_with("Condition=\"'$(AcaciaBrowser)' == 'true'\">"), "{group}");
    let (removed, _) = group.split_once("<SupportedPlatform Include=\"browser\" />").unwrap();
    assert!(
        removed.contains("<SupportedPlatform Remove=\"@(SupportedPlatform)\" />"),
        "a browser build still names the platforms of a desktop build:\n{group}"
    );
}

#[test]
fn coreclr_publish_size_knobs_are_gated_overridable_and_default_to_readytorun() {
    let targets = read_acacia_sdk_targets();
    let block = targets
        .split_once("<PropertyGroup Condition=\"'$(AcaciaSelfContainedPublish)' == 'true'\">")
        .and_then(|(_, tail)| tail.split_once("</PropertyGroup>"))
        .map(|(block, _)| block)
        .expect("Acacia.Sdk targets must contain the AcaciaSelfContainedPublish size block");

    assert!(
        block.contains(
            "<InvariantGlobalization Condition=\"'$(InvariantGlobalization)' == ''\">true</InvariantGlobalization>"
        ),
        "InvariantGlobalization must default to true, overridable:\n{block}"
    );
    for (property, value) in [
        ("DebuggerSupport", "false"),
        ("UseSystemResourceKeys", "true"),
        ("EventSourceSupport", "false"),
        ("EnableUnsafeBinaryFormatterSerialization", "false"),
        ("MetadataUpdaterSupport", "false"),
        ("HttpActivityPropagationSupport", "false"),
    ] {
        assert!(
            block.contains(&format!(
                "<{property} Condition=\"'$({property})' == ''\">{value}</{property}>"
            )),
            "{property} must default to {value}, overridable:\n{block}"
        );
    }
    assert!(
        block.contains(
            "<AcaciaPublishReadyToRun Condition=\"'$(AcaciaPublishReadyToRun)' == ''\">true</AcaciaPublishReadyToRun>"
        ),
        "AcaciaPublishReadyToRun must default to true:\n{block}"
    );
    assert!(
        block.contains("<PublishReadyToRun>$(AcaciaPublishReadyToRun)</PublishReadyToRun>"),
        "PublishReadyToRun must be driven by AcaciaPublishReadyToRun:\n{block}"
    );
}

#[test]
fn prepare_sdk_writes_state_files_for_project_and_standalone_modes() {
    let dir = tempfile::tempdir().unwrap();
    let engine_dir = dir.path().join("engine");
    std::fs::create_dir_all(&engine_dir).unwrap();
    let engine_dll = engine_dir.join("Acacia.Engine.dll");
    let editor_dll = engine_dir.join("Acacia.Editor.dll");
    let testing_dll = engine_dir.join("Acacia.Testing.dll");
    let test_runtime = engine_dir.join(acacia_paths::install::test_runtime_library_name());
    std::fs::write(&engine_dll, b"engine").unwrap();
    std::fs::write(&editor_dll, b"editor").unwrap();
    std::fs::write(&testing_dll, b"testing").unwrap();
    std::fs::write(&test_runtime, b"test runtime").unwrap();

    // Project mode with <name>.acaprj
    let project_dir = dir.path().join("game");
    let scripts_dir = project_dir.join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts_dir).unwrap();
    std::fs::write(
        project_dir.join("sdk-prep.acaprj"),
        concat!(
            "[project]\n",
            "[engine]\nversion = \"0.1.0\"\n",
            "[engine.packages]\nenabled = [\"acacia-script-cs\"]\n",
        ),
    )
    .unwrap();
    let entry_csproj = scripts_dir.join("SdkPrep.csproj");
    std::fs::write(&entry_csproj, "<Project Sdk=\"Acacia.Sdk\" />").unwrap();
    let state_dir = dir.path().join("state-project");

    let output = sdk_prepare::prepare_sdk_from(
        &SdkPrepareOptions {
            project_dir: project_dir.clone(),
            configuration: "Debug".to_string(),
            state_dir: state_dir.clone(),
            editor: true,
            browser: false,
            native_aot: false,
            role: RuntimeRole::Client,
            test_assembly: true,
            standalone: false,
        },
        &acacia_paths::ManagedToolSource::EngineDir(engine_dir.clone()),
        &acacia_paths::engine_source_root(),
        no_engine_output_root,
    )
    .unwrap();
    assert_eq!(output.engine_assembly, engine_dll);
    assert_eq!(output.editor_assembly.as_deref(), Some(editor_dll.as_path()));
    assert_eq!(
        output.testing_assembly.as_deref(),
        Some(testing_dll.as_path())
    );
    assert_eq!(
        output.entry_project.as_deref(),
        Some(dunce::canonicalize(&entry_csproj).unwrap().as_path())
    );
    assert_eq!(
        std::fs::read_to_string(state_dir.join("engine-assembly.txt")).unwrap().trim(),
        engine_dll.display().to_string()
    );
    assert_eq!(
        std::fs::read_to_string(state_dir.join("editor-assembly.txt")).unwrap().trim(),
        editor_dll.display().to_string()
    );
    assert_eq!(
        std::fs::read_to_string(state_dir.join("testing-assembly.txt")).unwrap().trim(),
        testing_dll.display().to_string()
    );
    assert_eq!(output.test_runtime.as_deref(), Some(test_runtime.as_path()));
    assert_eq!(
        std::fs::read_to_string(state_dir.join("test-runtime.txt")).unwrap().trim(),
        test_runtime.display().to_string()
    );
    assert!(output.package_defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_SCRIPT_CS"));

    // Standalone mode (package library without <name>.acaprj)
    let standalone_dir = dir.path().join("standalone");
    std::fs::create_dir_all(&standalone_dir).unwrap();
    let standalone_state = dir.path().join("state-standalone");
    let standalone_out = sdk_prepare::prepare_sdk_from(
        &SdkPrepareOptions {
            project_dir: standalone_dir,
            configuration: "Debug".to_string(),
            state_dir: standalone_state.clone(),
            editor: false,
            browser: false,
            native_aot: false,
            role: RuntimeRole::Client,
            test_assembly: false,
            standalone: true,
        },
        &acacia_paths::ManagedToolSource::EngineDir(engine_dir.clone()),
        &acacia_paths::engine_source_root(),
        no_engine_output_root,
    )
    .unwrap();
    assert_eq!(standalone_out.engine_assembly, engine_dll);
    assert!(standalone_out.editor_assembly.is_none());
    assert!(standalone_out.testing_assembly.is_none());
    assert!(standalone_out.test_runtime.is_none());
    assert!(standalone_out.entry_project.is_none());
    assert!(standalone_out.package_defines.is_empty());
    assert!(!standalone_state.join("editor-assembly.txt").exists());
    assert!(!standalone_state.join("testing-assembly.txt").exists());
    assert!(!standalone_state.join("test-runtime.txt").exists());
}

#[test]
fn prepare_sdk_writes_the_player_build_defines_of_each_role() {
    let dir = tempfile::tempdir().unwrap();
    let engine_dir = dir.path().join("engine");
    std::fs::create_dir_all(&engine_dir).unwrap();
    std::fs::write(engine_dir.join("Acacia.Engine.dll"), b"engine").unwrap();
    std::fs::write(engine_dir.join("Acacia.Editor.dll"), b"editor").unwrap();
    let project_dir = dir.path().join("game");
    std::fs::create_dir_all(&project_dir).unwrap();
    // acacia-http-server ships only in a dedicated server; the packages need
    // no build-tool feature, so every build of this crate runs the test.
    std::fs::write(
        project_dir.join("roles.acaprj"),
        concat!(
            "[project]\n",
            "[engine.packages]\nenabled = [\"acacia-http-server\", \"acacia-platform-linux\"]\n",
        ),
    )
    .unwrap();
    let prepare = |editor: bool, role: RuntimeRole, standalone: bool| {
        sdk_prepare::prepare_sdk_from(
            &SdkPrepareOptions {
                project_dir: project_dir.clone(),
                configuration: "Debug".to_string(),
                state_dir: dir.path().join(format!("state-{editor}-{}-{standalone}", role.as_str())),
                editor,
                browser: false,
                native_aot: false,
                role,
                test_assembly: false,
                standalone,
            },
            &acacia_paths::ManagedToolSource::EngineDir(engine_dir.clone()),
            &acacia_paths::engine_source_root(),
            no_engine_output_root,
        )
        .unwrap()
        .package_defines
    };
    let player_defines = |ctx: &BuildContext| managed_build_defines(Some(&ctx.runtime_packages), ctx.role.is_server());
    let client = BuildContext::new(
        &project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let server = BuildContext::new(
        &project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Server,
        None,
    )
    .unwrap();

    let client_defines = prepare(false, RuntimeRole::Client, false);
    assert_eq!(client_defines, player_defines(&client));
    assert_eq!(
        client_defines,
        "ACACIA_ENGINE_PACKAGE_FILTERED;ACACIA_ENGINE_PACKAGE_ACACIA_CORE;ACACIA_ENGINE_PACKAGE_ACACIA_HTTP;\
         ACACIA_ENGINE_PACKAGE_ACACIA_PLATFORM_BUILD;ACACIA_ENGINE_PACKAGE_ACACIA_PLATFORM_LINUX"
    );
    let server_defines = prepare(false, RuntimeRole::Server, false);
    assert_eq!(server_defines, player_defines(&server));
    assert_eq!(
        server_defines,
        "ACACIA_ENGINE_PACKAGE_FILTERED;ACACIA_ENGINE_PACKAGE_ACACIA_CORE;ACACIA_ENGINE_PACKAGE_ACACIA_HTTP;\
         ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER;ACACIA_ENGINE_PACKAGE_ACACIA_PLATFORM_BUILD;\
         ACACIA_ENGINE_PACKAGE_ACACIA_PLATFORM_LINUX;ACACIA_SERVER"
    );

    // The editor compiles every enabled package's C#; the server role still
    // adds its define.
    let every_package = "ACACIA_ENGINE_PACKAGE_FILTERED;ACACIA_ENGINE_PACKAGE_ACACIA_CORE;\
                         ACACIA_ENGINE_PACKAGE_ACACIA_HTTP;ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER;\
                         ACACIA_ENGINE_PACKAGE_ACACIA_PLATFORM_BUILD;ACACIA_ENGINE_PACKAGE_ACACIA_PLATFORM_LINUX";
    assert_eq!(prepare(true, RuntimeRole::Client, false), every_package);
    assert_eq!(prepare(true, RuntimeRole::Server, false), format!("{every_package};ACACIA_SERVER"));

    // Without a manifest no package filter applies.
    assert_eq!(prepare(false, RuntimeRole::Client, true), "");
    assert_eq!(prepare(false, RuntimeRole::Server, true), "ACACIA_SERVER");
}

/// The engine output root of a `prepare_sdk_from` that must take a prebuilt
/// engine, which never asks for one.
fn no_engine_output_root() -> Result<PathBuf, BuildError> {
    panic!("a prebuilt engine asked for the engine output root")
}

#[test]
fn prepare_sdk_fails_before_any_build_when_a_prebuilt_source_lacks_its_engine() {
    let dir = tempfile::tempdir().unwrap();
    let empty = dir.path().join("empty");
    let project_dir = dir.path().join("standalone");
    std::fs::create_dir_all(&empty).unwrap();
    std::fs::create_dir_all(&project_dir).unwrap();
    let options = SdkPrepareOptions {
        project_dir,
        configuration: "Debug".to_string(),
        state_dir: dir.path().join("state"),
        editor: true,
        browser: false,
        native_aot: false,
        role: RuntimeRole::Client,
        test_assembly: false,
        standalone: true,
    };
    let missing = |source: acacia_paths::ManagedToolSource| match sdk_prepare::prepare_sdk_from(
        &options,
        &source,
        &acacia_paths::engine_source_root(),
        no_engine_output_root,
    ) {
        Err(BuildError::ManagedBuild(error)) => *error,
        other => panic!("a prebuilt source without an engine must fail, not build: {other:?}"),
    };

    assert!(matches!(
        missing(acacia_paths::ManagedToolSource::EngineDir(empty.clone())),
        crate::error::ManagedBuildError::EngineDirMissingEngineDll { dir } if dir == empty
    ));
    assert!(matches!(
        missing(acacia_paths::ManagedToolSource::Install(empty.clone())),
        crate::error::ManagedBuildError::BundleMissingEngineDll { dir } if dir == empty
    ));
}

#[test]
fn browser_publish_cache_cleanup_removes_project_scoped_browser_wasm_slices() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("browser-cache.acaprj"),
        concat!(
            "[project]\n",
            "[engine]\nversion = \"0.1.0\"\n",
            "[engine.packages]\nenabled = []\n",
        ),
    )
    .unwrap();
    let context = BuildContext::new(
        dir.path(),
        BuildProfile::Dev,
        TargetPlatform::Web,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let scripts_dir = dir.path().join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts_dir).unwrap();
    let csproj = scripts_dir.join("GameAssembly.csproj");
    std::fs::write(&csproj, "<Project Sdk=\"Acacia.Sdk\" />").unwrap();

    let browser_bin = scripts_dir.join("bin/Debug/net10.0/browser-wasm");
    let normal_bin = scripts_dir.join("bin/Debug/net10.0/native");
    let browser_obj = scripts_dir.join("obj/Debug/net10.0/browser-wasm");
    let browser_relink = browser_obj.join("wasm/for-publish");
    let normal_obj = scripts_dir.join("obj/Debug/net10.0/ref");
    let cache_dir = context.paths.cache_dir().to_path_buf();
    let cache_browser_bin = cache_dir.join("scripts/bin/GameAssembly/Debug/net10.0/browser-wasm");
    let cache_normal_bin = cache_dir.join("scripts/bin/GameAssembly/Debug/net10.0/native");
    let cache_browser_obj = cache_dir.join("scripts/obj/GameAssembly/Debug/net10.0/browser-wasm");
    let cache_browser_relink = cache_browser_obj.join("wasm/for-publish");
    let cache_normal_obj = cache_dir.join("scripts/obj/GameAssembly/Debug/net10.0/ref");
    let release_browser_obj =
        cache_dir.join("scripts/obj/GameAssembly/Release/net10.0/browser-wasm");
    std::fs::create_dir_all(&browser_bin).unwrap();
    std::fs::create_dir_all(&normal_bin).unwrap();
    std::fs::create_dir_all(&browser_relink).unwrap();
    std::fs::create_dir_all(&normal_obj).unwrap();
    std::fs::create_dir_all(&cache_browser_bin).unwrap();
    std::fs::create_dir_all(&cache_normal_bin).unwrap();
    std::fs::create_dir_all(&cache_browser_relink).unwrap();
    std::fs::create_dir_all(&cache_normal_obj).unwrap();
    std::fs::create_dir_all(&release_browser_obj).unwrap();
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
    std::fs::write(release_browser_obj.join("keep.txt"), "keep").unwrap();

    let capture = |threads: &str| {
        BrowserPublishReceipt::capture(&context, "10.0.405", &[format!("-p:WasmEnableThreads={threads}")], &[])
            .unwrap()
    };
    let finished = std::time::SystemTime::now() + std::time::Duration::from_secs(60);

    capture("true").record(&context, finished).unwrap();
    prepare_browser_wasm_publish_cache(&context, "Debug", &capture("true")).unwrap();

    assert!(!cache_dir.join("scripts/browser-publish.toml").exists());
    assert!(cache_browser_bin.join("Acacia.Engine.dll").exists());
    assert!(cache_browser_relink.join("pinvoke-table.h").exists());

    capture("true").record(&context, finished).unwrap();
    prepare_browser_wasm_publish_cache(&context, "Debug", &capture("false")).unwrap();

    assert!(!cache_dir.join("scripts/browser-publish.toml").exists());
    assert!(browser_bin.join("Acacia.Engine.dll").exists());
    assert!(browser_obj.join("keep.txt").exists());
    assert!(normal_bin.join("keep.dll").exists());
    assert!(normal_obj.join("keep.txt").exists());
    assert!(!cache_browser_bin.exists());
    assert!(!cache_browser_obj.exists());
    assert!(cache_normal_bin.join("keep.dll").exists());
    assert!(cache_normal_obj.join("keep.txt").exists());
    assert!(release_browser_obj.join("keep.txt").exists());
}

#[test]
fn browser_release_stages_only_runtime_files_and_managed_assemblies() {
    let publish_dir = tempfile::tempdir().unwrap();
    let output_dir = tempfile::tempdir().unwrap();
    let runtime_files = [
        "dotnet.js",
        "dotnet.native.js",
        "dotnet.native.worker.mjs",
        "dotnet.native.wasm",
        "dotnet.runtime.js",
        "GameAssembly.dll",
        "Acacia.Engine.dll",
        "System.Private.CoreLib.dll",
    ];
    for name in runtime_files {
        std::fs::write(publish_dir.path().join(name), name).unwrap();
    }

    let publish_only_artifacts = [
        "GameAssembly.pdb",
        "GameAssembly.deps.json",
        "GameAssembly.runtimeconfig.json",
        "dotnet.diagnostics.js",
        "dotnet.diagnostics.js.map",
        "dotnet.native.js.symbols",
        "dotnet.runtime.js.map",
        "dotnet.js.map",
        "dotnet.d.ts",
        "dotnet.es6.extpost.js",
        "dotnet.es6.lib.js",
        "dotnet.es6.pre.js",
        "emcc-default.rsp",
        "emcc-link.rsp",
        "libmonosgen-2.0.a",
        "runtime.c",
        "runtime.h",
        "runtime.o",
        "package.json",
        "wasm-props.json",
    ];
    for name in publish_only_artifacts {
        std::fs::write(publish_dir.path().join(name), name).unwrap();
    }
    let nested_artifacts = publish_dir.path().join("native-build");
    std::fs::create_dir_all(&nested_artifacts).unwrap();
    std::fs::write(nested_artifacts.join("pinvoke-table.h"), "header").unwrap();

    stage_browser_wasm_release_runtime(publish_dir.path(), output_dir.path(), "GameAssembly")
        .unwrap();

    let mut staged = std::fs::read_dir(output_dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect::<Vec<_>>();
    staged.sort();
    let mut expected = runtime_files
        .into_iter()
        .map(str::to_string)
        .collect::<Vec<_>>();
    expected.sort();
    assert_eq!(staged, expected);

    web_boot::write_dotnet_boot_config(output_dir.path(), "GameAssembly", Some("release")).unwrap();
    let boot = std::fs::read_to_string(output_dir.path().join("dotnet.boot.js")).unwrap();
    assert!(boot.contains("GameAssembly.dll"));
    assert!(boot.contains("Acacia.Engine.dll"));
    assert!(boot.contains("System.Private.CoreLib.dll"));
    assert!(boot.contains("dotnet.native.wasm?v=release"));
    assert!(boot.contains("dotnet.native.js"));
    assert!(boot.contains("dotnet.runtime.js"));
    assert!(boot.contains(r#"jsModuleWorker: [{ name: "dotnet.native.worker.mjs" }]"#));
    for artifact in publish_only_artifacts {
        assert!(
            !boot.contains(artifact),
            "release boot config referenced publish-only artifact {artifact}"
        );
    }
    for reference in boot.split("{ name: \"").skip(1) {
        let name = reference.split('"').next().unwrap();
        let file_name = name.split('?').next().unwrap();
        assert!(
            output_dir.path().join(file_name).is_file(),
            "release boot config references missing file {file_name}"
        );
    }
}

#[test]
fn browser_release_staging_fails_when_a_required_runtime_file_is_missing() {
    let publish_dir = tempfile::tempdir().unwrap();
    let output_dir = tempfile::tempdir().unwrap();
    for name in [
        "dotnet.js",
        "dotnet.native.wasm",
        "dotnet.runtime.js",
        "GameAssembly.dll",
    ] {
        std::fs::write(publish_dir.path().join(name), name).unwrap();
    }

    let error =
        stage_browser_wasm_release_runtime(publish_dir.path(), output_dir.path(), "GameAssembly")
            .unwrap_err();

    assert!(
        matches!(
            error,
            BuildError::Web(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::WebBuildError::MissingBrowserRuntimeAsset { name }
                        if name == "dotnet.native.js"
                )
        ),
        "unexpected error: {error:?}"
    );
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
fn an_install_prepares_the_engine_of_the_role_and_package_set_beside_the_assemblies_it_ships() {
    let dir = tempfile::tempdir().unwrap();
    let tree = dir.path().join("tree");
    let snapshot = fake_engine_snapshot(&tree);
    let bundle = acacia_paths::install::Bundle::prefix(tree);
    let bundled = bundle.dotnet_dir();
    std::fs::create_dir_all(&bundled).unwrap();
    std::fs::write(bundled.join("Acacia.Engine.dll"), b"the bundle's editor engine").unwrap();
    std::fs::write(bundled.join("Acacia.Editor.dll"), b"the bundle's editor").unwrap();
    std::fs::write(bundled.join("Acacia.Testing.dll"), b"the bundle's test API").unwrap();
    std::fs::write(bundle.test_runtime_library(), b"the bundle's test runtime").unwrap();
    let project_dir = dir.path().join("game");
    std::fs::create_dir_all(&project_dir).unwrap();
    std::fs::write(
        project_dir.join("installed-server.acaprj"),
        concat!(
            "[project]\n",
            "[engine.packages]\nenabled = [\"acacia-http-server\", \"acacia-platform-linux\"]\n",
        ),
    )
    .unwrap();
    let engine_output_root = dir.path().join("cache/engine/snapshot");
    let snapshot_files = file_inventory(&snapshot);
    let prepare = |editor: bool, browser: bool| {
        sdk_prepare::prepare_sdk_from(
            &SdkPrepareOptions {
                project_dir: project_dir.clone(),
                configuration: "Debug".to_string(),
                state_dir: dir.path().join(format!("state-{editor}-{browser}")),
                editor,
                browser,
                native_aot: false,
                role: RuntimeRole::Server,
                test_assembly: true,
                standalone: false,
            },
            &acacia_paths::ManagedToolSource::Install(bundled.clone()),
            &snapshot,
            || Ok(engine_output_root.clone()),
        )
        .unwrap()
    };

    let player = prepare(false, false);
    assert!(player.package_defines.ends_with(";ACACIA_SERVER"), "{}", player.package_defines);
    assert_eq!(
        player.engine_assembly,
        super::dotnet_output::script_engine_settings(&player.package_defines, None)
            .output_root(&engine_output_root)
            .join("bin/Acacia.Engine/Debug/net10.0/Acacia.Engine.dll")
    );
    let engine = std::fs::read(&player.engine_assembly).unwrap();
    assert!(
        engine.windows(b"ServerOnlyMarker".len()).any(|window| window == b"ServerOnlyMarker"),
        "the server player's engine lacks its role's code"
    );
    assert_eq!(player.editor_assembly, None);
    assert_eq!(player.testing_assembly, Some(bundled.join("Acacia.Testing.dll")));
    assert_eq!(player.test_runtime, Some(bundle.test_runtime_library()));

    // The editor compiles against the editor engine of the same package set
    // and role, not the bundle's.
    let editor = prepare(true, false);
    assert_eq!(
        editor.engine_assembly,
        acacia_scripting_build::EngineBuildSettings {
            package_defines: &editor.package_defines,
            ..acacia_scripting_build::WHOLE_ENGINE
        }
        .output_root(&engine_output_root)
        .join("bin/Acacia.Engine/Debug/net10.0/Acacia.Engine.dll")
    );
    assert!(editor.engine_assembly.is_file());
    assert_eq!(editor.editor_assembly, Some(bundled.join("Acacia.Editor.dll")));
    assert_eq!(editor.testing_assembly, Some(bundled.join("Acacia.Testing.dll")));

    // The test API of the bundle is a native player's.
    let browser = prepare(false, true);
    assert_eq!(
        browser.testing_assembly,
        Some(
            super::dotnet_output::browser_engine_settings(&browser.package_defines)
                .output_root(&engine_output_root)
                .join("bin/Acacia.Testing/Debug/net10.0/Acacia.Testing.dll")
        )
    );
    assert_eq!(
        file_inventory(&snapshot),
        snapshot_files,
        "prepare-sdk wrote into the engine snapshot"
    );
}

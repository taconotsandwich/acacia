#[test]
fn browser_targets_use_absolute_generated_paths() {
    let dir = tempfile::tempdir().unwrap();
    let scripts_dir = dir.path().join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts_dir).unwrap();
    let csproj = scripts_dir.join("GameAssembly.csproj");
    std::fs::write(&csproj, "<Project />").unwrap();

    let cache_dir =
        Path::new(acacia_paths::PROJECT_MACHINE_LOCAL_DIR).join(acacia_paths::PROJECT_CACHE_DIR);
    let extra_compile = cache_dir.join("web-bridge/AcaciaBrowserExports.g.cs");
    let engine_dll = cache_dir.join("browser-engine/Acacia.Engine.dll");
    let injected = inject_source_generator_targets_with_extra_compile(
        &csproj,
        Some(&extra_compile),
        Some(&engine_dll),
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
    let scripts_dir = dir.path().join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts_dir).unwrap();
    let csproj = scripts_dir.join("GameAssembly.csproj");
    std::fs::write(&csproj, "<Project />").unwrap();

    let cache_dir =
        Path::new(acacia_paths::PROJECT_MACHINE_LOCAL_DIR).join(acacia_paths::PROJECT_CACHE_DIR);
    let extra_compile = cache_dir.join("web-bridge/AcaciaBrowserExports.g.cs");
    let engine_dll = cache_dir.join("browser-engine/Acacia.Engine.dll");
    let injected = inject_source_generator_targets_with_extra_compile(
        &csproj,
        Some(&extra_compile),
        Some(&engine_dll),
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
fn browser_targets_export_the_managed_memory_with_the_bridge() {
    // The managed bridge installs its audio processor host at every managed
    // boot, and the host needs the managed WebAssembly.Memory. A build without
    // the audio worklet is not threaded, so Emscripten keeps the memory off the
    // module unless the bridge's items export it.
    let dir = tempfile::tempdir().unwrap();
    let scripts_dir = dir.path().join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts_dir).unwrap();
    let csproj = scripts_dir.join("GameAssembly.csproj");
    std::fs::write(&csproj, "<Project />").unwrap();

    let injected = inject_source_generator_targets_with_extra_compile(&csproj, None, None).unwrap();
    let targets_path = injected.path.clone().unwrap();
    let targets = std::fs::read_to_string(&targets_path).unwrap();
    let bridge = targets
        .split("<ItemGroup ")
        .find(|group| group.contains("<NativeFileReference Include=\"$(AcaciaWebBridgeC)\" />"))
        .unwrap_or_else(|| panic!("no bridge item group:\n{targets}"));
    assert!(
        bridge.starts_with(
            "Condition=\"'$(AcaciaBrowser)' == 'true' And '$(AcaciaWebBridgeC)' != ''\">"
        ),
        "{bridge}"
    );
    assert!(
        bridge.contains("<EmccExportedRuntimeMethod Include=\"wasmMemory\" />"),
        "{bridge}"
    );

    injected.cleanup().unwrap();
}

#[test]
fn coreclr_source_generator_project_reference_removes_game_global_properties() {
    let dir = tempfile::tempdir().unwrap();
    let scripts_dir = dir.path().join("assets/scripts/csharp");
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
    let scripts_dir = dir.path().join("assets/scripts/csharp");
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
fn coreclr_injection_rejects_user_targets_even_when_they_copy_the_generated_comment() {
    // acacia build owns Directory.Build.targets in the scripts dir: it is how the
    // Acacia source generator is attached as an analyzer. A user-authored file
    // there would silently displace the analyzer. Generated-looking text is not
    // proof of ownership, so every pre-existing file must be preserved.
    let dir = tempfile::tempdir().unwrap();
    let scripts_dir = dir.path().join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts_dir).unwrap();
    let csproj = scripts_dir.join("GameAssembly.csproj");
    std::fs::write(&csproj, "<Project />").unwrap();
    let user_targets = scripts_dir.join("Directory.Build.targets");
    let user_contents = r#"<Project>
  <!-- Auto-generated by acacia build. Removed at the end of the build. -->
  <Target Name="UserOwned" />
</Project>"#;
    std::fs::write(&user_targets, user_contents).unwrap();

    let error = inject_source_generator_targets(&csproj)
        .err()
        .expect("a user-authored Directory.Build.targets must fail the script build");

    let message = error.to_string();
    assert!(
        message.contains(&user_targets.display().to_string()),
        "error must name the conflicting targets file:\n{message}"
    );
    assert!(
        message.contains("Directory.Build.targets"),
        "error must name the file acacia build owns:\n{message}"
    );
    assert_eq!(
        std::fs::read_to_string(&user_targets).unwrap(),
        user_contents,
        "generated-looking user targets must never be overwritten"
    );
}

#[test]
fn coreclr_injection_recovers_owned_targets_after_interruption() {
    let dir = tempfile::tempdir().unwrap();
    let scripts_dir = dir.path().join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts_dir).unwrap();
    let csproj = scripts_dir.join("GameAssembly.csproj");
    std::fs::write(&csproj, "<Project />").unwrap();

    let crashed = inject_source_generator_targets(&csproj).unwrap();
    let leftover = crashed.path.clone().unwrap();
    drop(crashed);
    assert!(leftover.exists());

    let recovered = inject_source_generator_targets(&csproj).unwrap();
    assert_eq!(recovered.path.as_ref(), Some(&leftover));
    recovered.cleanup().unwrap();
    assert!(!leftover.exists());
}

#[test]
fn coreclr_injection_preserves_live_build_and_edited_leftover() {
    let dir = tempfile::tempdir().unwrap();
    let csproj = dir.path().join("Game.csproj");
    let live = inject_source_generator_targets(&csproj).unwrap();
    let targets = live.path.clone().unwrap();
    assert!(inject_source_generator_targets(&csproj)
        .err()
        .unwrap()
        .to_string()
        .contains("another Acacia script build"));
    drop(live);
    std::fs::write(&targets, "<Project><Target Name=\"UserEdit\" /></Project>").unwrap();
    let before = std::fs::read(&targets).unwrap();
    assert!(inject_source_generator_targets(&csproj).is_err());
    assert_eq!(std::fs::read(&targets).unwrap(), before);
}

#[test]
fn coreclr_cleanup_preserves_targets_modified_during_build() {
    let dir = tempfile::tempdir().unwrap();
    let csproj = dir.path().join("Game.csproj");
    let live = inject_source_generator_targets(&csproj).unwrap();
    let targets = live.path.clone().unwrap();
    std::fs::write(&targets, "<Project />").unwrap();
    assert!(live.cleanup().is_err());
    assert_eq!(std::fs::read_to_string(targets).unwrap(), "<Project />");
}

#[test]
fn coreclr_publish_size_knobs_are_gated_overridable_and_default_to_readytorun() {
    // The size-focused CoreCLR publish knobs live in the injected
    // Directory.Build.targets, gated on the AcaciaSelfContainedPublish marker that
    // only publish_coreclr_self_contained sets. Each is applied conditionally so a
    // game can restore the framework default from its own csproj, and ReadyToRun
    // stays on by default via the AcaciaPublishReadyToRun mapping (no forced
    // -p:PublishReadyToRun global, which would make the opt-out impossible).
    let dir = tempfile::tempdir().unwrap();
    let scripts_dir = dir.path().join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts_dir).unwrap();
    let csproj = scripts_dir.join("GameAssembly.csproj");
    std::fs::write(&csproj, "<Project />").unwrap();

    let injected = inject_source_generator_targets_with_extra_compile(&csproj, None, None).unwrap();
    let targets_path = injected.path.clone().unwrap();
    let targets = std::fs::read_to_string(&targets_path).unwrap();

    // The whole block is scoped to the self-contained CoreCLR publish so the dev,
    // NativeAOT, and browser paths never inherit these defaults.
    let block = targets
        .split_once("<PropertyGroup Condition=\"'$(AcaciaSelfContainedPublish)' == 'true'\">")
        .and_then(|(_, tail)| tail.split_once("</PropertyGroup>"))
        .map(|(block, _)| block)
        .expect("generated targets must contain the AcaciaSelfContainedPublish size block");

    // InvariantGlobalization defaults to true but only when the game has not set
    // it, so `<InvariantGlobalization>false</...>` in the csproj wins.
    assert!(
        block.contains(
            "<InvariantGlobalization Condition=\"'$(InvariantGlobalization)' == ''\">true</InvariantGlobalization>"
        ),
        "InvariantGlobalization must default to true, overridable:\n{block}"
    );
    // The required release feature switches, each conditional (overridable).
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
    // ReadyToRun stays on by default and is driven by the Acacia* opt-out property
    // rather than a forced global, so a game can publish with it off.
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

    injected.cleanup().unwrap();
    assert!(!targets_path.exists());
}

#[test]
fn browser_publish_cache_cleanup_removes_project_scoped_browser_wasm_slices() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("acacia.toml"), "[project]\nname = \"browser-cache\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n").unwrap();
    let context = BuildContext::new(dir.path(), BuildProfile::Dev, TargetPlatform::Web).unwrap();
    let scripts_dir = dir.path().join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts_dir).unwrap();
    let csproj = scripts_dir.join("GameAssembly.csproj");
    std::fs::write(&csproj, "<Project />").unwrap();

    let browser_bin = scripts_dir.join("bin/Debug/net10.0/browser-wasm");
    let normal_bin = scripts_dir.join("bin/Debug/net10.0/native");
    let browser_obj = scripts_dir.join("obj/Debug/net10.0/browser-wasm");
    let browser_relink = browser_obj.join("wasm/for-publish");
    let normal_obj = scripts_dir.join("obj/Debug/net10.0/ref");
    let cache_dir = acacia_paths::project_cache_dir(dir.path());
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

    clean_browser_wasm_publish_cache(&context, &csproj, "Debug").unwrap();

    assert!(!browser_bin.exists());
    assert!(!browser_obj.exists());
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

    assert!(error.to_string().contains("dotnet.native.js"));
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

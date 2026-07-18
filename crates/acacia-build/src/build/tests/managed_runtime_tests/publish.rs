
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
fn coreclr_publish_size_knobs_are_gated_overridable_and_default_to_readytorun() {
    // The size-focused CoreCLR publish knobs live in the injected
    // Directory.Build.targets, gated on the AcaciaSelfContainedPublish marker that
    // only publish_coreclr_self_contained sets. Each is applied conditionally so a
    // game can restore the framework default from its own csproj, and ReadyToRun
    // stays on by default via the AcaciaPublishReadyToRun mapping (no forced
    // -p:PublishReadyToRun global, which would make the opt-out impossible).
    let dir = tempfile::tempdir().unwrap();
    let scripts_dir = dir.path().join("assets/scripts");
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
    // The required Release/Dist feature switches, each conditional (overridable).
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
        .join(".acacia-cache/scripts/bin/GameAssembly/Debug/net10.0/browser-wasm");
    let cache_normal_bin = dir
        .path()
        .join(".acacia-cache/scripts/bin/GameAssembly/Debug/net10.0/native");
    let cache_browser_obj = dir
        .path()
        .join(".acacia-cache/scripts/obj/GameAssembly/Debug/net10.0/browser-wasm");
    let cache_browser_relink = cache_browser_obj.join("wasm/for-publish");
    let cache_normal_obj = dir
        .path()
        .join(".acacia-cache/scripts/obj/GameAssembly/Debug/net10.0/ref");
    let release_browser_obj = dir
        .path()
        .join(".acacia-cache/scripts/obj/GameAssembly/Release/net10.0/browser-wasm");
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

    clean_browser_wasm_publish_cache(dir.path(), &csproj, "Debug").unwrap();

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

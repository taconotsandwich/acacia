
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
            default_features: false,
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
fn headless_runtime_features_drop_client_only_packages() {
    let packages = acacia_engine_packages::resolve_engine_packages([
        "acacia-render2d",
        "acacia-ui",
        "acacia-audio",
        "acacia-physics2d",
        "acacia-net",
    ])
    .unwrap();

    let features = runtime_cargo_features_for_build(&packages, true, TargetPlatform::Linux);

    assert!(features.contains(&"server".to_string()));
    assert!(features.contains(&"acacia-core".to_string()));
    assert!(features.contains(&"acacia-physics2d".to_string()));
    assert!(features.contains(&"acacia-net".to_string()));
    for excluded in [
        "acacia-input",
        "acacia-render",
        "acacia-render2d",
        "acacia-ui",
        "acacia-audio",
        "acacia-window",
    ] {
        assert!(
            !features.contains(&excluded.to_string()),
            "headless runtime features should not include {excluded}: {features:?}"
        );
    }
}

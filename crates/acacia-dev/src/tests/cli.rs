#[test]
fn parses_verify_tiers() {
    for (name, expected) in [
        ("fast", VerifyTier::Fast),
        ("editor", VerifyTier::Editor),
        ("replay", VerifyTier::Replay),
        ("ui-doc", VerifyTier::UiDoc),
        ("input", VerifyTier::Input),
        ("viewport", VerifyTier::Viewport),
        ("tilemap", VerifyTier::Tilemap),
        ("physics", VerifyTier::Physics),
        ("packed-player", VerifyTier::PackedPlayer),
        ("test-framework", VerifyTier::TestFramework),
        ("acceptance", VerifyTier::Acceptance),
        ("coreclr", VerifyTier::CoreClr),
        ("gpu", VerifyTier::Gpu),
        ("gpu-software", VerifyTier::GpuSoftware),
        ("gpu-runtime", VerifyTier::GpuRuntime),
        ("gpu-readback", VerifyTier::GpuReadback),
        ("gpu-shell", VerifyTier::GpuShell),
        ("ui-linux", VerifyTier::UiLinux),
        ("ui-mac", VerifyTier::UiMac),
        ("dogfood", VerifyTier::Dogfood),
        ("dogfood-runtime", VerifyTier::DogfoodRuntime),
        ("feature-isolation", VerifyTier::FeatureIsolation),
        ("release", VerifyTier::Release),
        ("quality", VerifyTier::Quality),
        ("mac", VerifyTier::Mac),
        ("linux", VerifyTier::Linux),
        ("windows", VerifyTier::Windows),
        ("all", VerifyTier::AllAvailable),
    ] {
        assert_eq!(VerifyTier::parse(name).unwrap(), expected, "{name}");
    }

    for non_canonical in [
        "verify-fast",
        "route-schema",
        "canvas",
        "physics2d",
        "linux-ui",
        "macos",
        "all-available",
        "build-matrix",
        "device-smoke",
        "android",
        "all-strict",
    ] {
        assert!(
            VerifyTier::parse(non_canonical).is_err(),
            "accepted non-canonical tier {non_canonical}"
        );
    }
}

#[test]
fn parses_verify_runner_options() {
    let options = VerifyOptions::parse(vec![
        "editor".into(),
        "--json".into(),
        "--keep-going".into(),
        "--no-prewarm".into(),
        "--only".into(),
        "snapshot".into(),
        "--only=shader".into(),
        "--skip=slow".into(),
        "--skip".into(),
        "flaky".into(),
        "--timeout=7".into(),
        "--jobs".into(),
        "4".into(),
        "--log-dir".into(),
        "target/custom-logs".into(),
    ])
    .unwrap();

    assert_eq!(options.tier, VerifyTier::Editor);
    assert!(options.json);
    assert!(options.keep_going);
    assert!(options.no_prewarm);
    assert_eq!(options.only, vec!["snapshot", "shader"]);
    assert_eq!(options.skip, vec!["slow", "flaky"]);
    assert_eq!(options.timeout_override, Some(Duration::from_secs(7)));
    assert_eq!(options.jobs.unwrap().get(), 4);
    assert_eq!(options.log_dir, Some(PathBuf::from("target/custom-logs")));
    assert_eq!(
        VerifyOptions::parse(vec!["--log-dir=".into()])
            .unwrap()
            .log_dir,
        Some(PathBuf::new())
    );
}

#[test]
fn parses_the_full_run_flag_beside_the_cache_and_filter_options() {
    let alone = VerifyOptions::parse(vec!["--all".into()]).unwrap();
    assert!(alone.all);
    assert!(!alone.no_cache);
    assert_eq!(alone.jobs, None);
    assert_eq!(alone.tier, VerifyTier::Fast);

    let combined = VerifyOptions::parse(vec![
        "mac".into(),
        "--all".into(),
        "--no-cache".into(),
        "--keep-going".into(),
        "--only".into(),
        "rustfmt".into(),
    ])
    .unwrap();
    assert!(combined.all);
    assert!(combined.no_cache);
    assert!(combined.keep_going);
    assert_eq!(combined.tier, VerifyTier::Mac);
    assert_eq!(combined.only, vec!["rustfmt"]);

    // The bare word stays the aggregate tier; only the flag bypasses the cache.
    let tier = VerifyOptions::parse(vec!["all".into()]).unwrap();
    assert_eq!(tier.tier, VerifyTier::AllAvailable);
    assert!(!tier.all);
}

#[test]
fn rejects_bad_verify_runner_options() {
    assert_eq!(
        VerifyOptions::parse(vec!["--timeout=0".into()]).unwrap_err(),
        "check: invalid value '0' for '--timeout <TIMEOUT_OVERRIDE>': timeout must be at least 1 second"
    );
    assert_eq!(
        VerifyOptions::parse(vec!["--timeout".into()]).unwrap_err(),
        "check: a value is required for '--timeout <TIMEOUT_OVERRIDE>' but none was supplied"
    );
    assert_eq!(
        VerifyOptions::parse(vec!["--jobs=0".into()]).unwrap_err(),
        "check: invalid value '0' for '--jobs <JOBS>': number would be zero for non-zero type"
    );
    assert_eq!(
        VerifyOptions::parse(vec!["--jobs".into()]).unwrap_err(),
        "check: a value is required for '--jobs <JOBS>' but none was supplied"
    );
    assert_eq!(
        VerifyOptions::parse(vec!["--only".into()]).unwrap_err(),
        "check: a value is required for '--only <ONLY>' but none was supplied"
    );
    assert_eq!(
        VerifyOptions::parse(vec!["--log-dir".into()]).unwrap_err(),
        "check: a value is required for '--log-dir <LOG_DIR>' but none was supplied"
    );

    let tier_error = VerifyOptions::parse(vec!["bogus".into()]).unwrap_err();
    assert!(
        tier_error.contains("unknown check tier 'bogus'"),
        "{tier_error}"
    );
    assert!(
        tier_error.contains("mac, linux, windows, or all"),
        "{tier_error}"
    );
    assert!(!tier_error.contains("Usage:"), "{tier_error}");
    assert!(VerifyOptions::parse(vec!["--help".into(), "--bogus".into()]).is_err());
}

#[test]
fn parses_editor_build_plan_options() {
    let options = EditorBuildPlanOptions::parse(vec![
        "--engine-profile=2d".into(),
        "--manifest-out".into(),
        "target/editor-package-build.json".into(),
        "--format=shell".into(),
    ])
    .unwrap();

    assert_eq!(options.engine_profile, "2d");
    assert_eq!(
        options.manifest_out,
        Some(PathBuf::from("target/editor-package-build.json"))
    );
    assert_eq!(options.format, EditorBuildPlanFormat::Shell);
    assert!(EditorBuildPlanOptions::parse(vec!["--json".into()]).is_err());
    assert!(EditorBuildPlanOptions::parse(vec!["--shell".into()]).is_err());

    let defaults = EditorBuildPlanOptions::parse(Vec::new()).unwrap();
    assert_eq!(defaults.engine_profile, "full");
    assert_eq!(defaults.format, EditorBuildPlanFormat::Json);

    let trimmed = EditorBuildPlanOptions::parse(vec![
        "--engine-profile".into(),
        "  2d  ".into(),
        "--manifest-out= target/plan.json ".into(),
    ])
    .unwrap();
    assert_eq!(trimmed.engine_profile, "2d");
    assert_eq!(
        trimmed.manifest_out,
        Some(PathBuf::from("target/plan.json"))
    );
    assert!(
        EditorBuildPlanOptions::parse(vec!["--help".into()])
            .unwrap()
            .help
    );

    let empty = EditorBuildPlanOptions::parse(vec!["--engine-profile= ".into()]).unwrap_err();
    assert!(empty.contains("--engine-profile requires a non-empty value"));
    let format = EditorBuildPlanOptions::parse(vec!["--format=yaml".into()]).unwrap_err();
    assert_eq!(
        format,
        "packages plan: invalid value 'yaml' for '--format <FORMAT>'"
    );
}

#[test]
fn parses_engine_package_sync_options() {
    let check = EnginePackageSyncOptions::parse(vec!["--check".into()]).unwrap();
    assert!(!check.write);
    assert!(!check.json);

    let write = EnginePackageSyncOptions::parse(vec!["--write".into(), "--json".into()]).unwrap();
    assert!(write.write);
    assert!(write.json);

    let last_check =
        EnginePackageSyncOptions::parse(vec!["--write".into(), "--check".into()]).unwrap();
    assert!(!last_check.write);
    let last_write =
        EnginePackageSyncOptions::parse(vec!["--check".into(), "--write".into()]).unwrap();
    assert!(last_write.write);
    assert!(
        EnginePackageSyncOptions::parse(vec!["--help".into()])
            .unwrap()
            .help
    );
    assert!(EnginePackageSyncOptions::parse(vec!["--bogus".into()]).is_err());
}

#[test]
fn bundle_dispatch_is_the_only_bundle_entrypoint() {
    assert!(run(vec!["bundle".into(), "build".into(), "--help".into()]).is_ok());
    assert!(run(vec!["bundle".into(), "install".into(), "--help".into()]).is_ok());
    assert!(run(vec!["bundle".into(), "reinstall".into(), "--help".into()]).is_ok());
    for command in ["install", "list", "use", "uninstall"] {
        assert!(run(vec![
            "bundle".into(),
            "dev".into(),
            command.into(),
            "--help".into()
        ])
        .is_ok());
    }
    assert!(run(vec!["bundle".into(), "list".into(), "--help".into()]).is_err());
    assert!(run(vec!["bundle".into(), "use".into(), "--help".into()]).is_err());
    assert!(run(vec!["bundle".into(), "uninstall".into(), "--help".into()]).is_ok());
    assert!(run(vec!["build".into(), "--help".into()]).is_err());
    assert!(run(vec!["install".into(), "--help".into()]).is_err());
    assert!(run(vec!["uninstall".into(), "--help".into()]).is_err());
    assert!(run(vec!["build-bundle".into(), "--help".into()]).is_err());
    assert!(run(vec!["verify".into(), "--help".into()]).is_err());
}

#[test]
fn editor_build_plan_resolves_named_toml_profile() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let profile_root = editor_build_profile_root(&workspace);

    let plan = resolve_editor_build_plan(&profile_root, "2d").unwrap();

    assert_eq!(plan.source, "profile");
    assert_eq!(plan.mode, "2d");
    assert_eq!(plan.profile_name, Some("2D Editor".to_string()));
    assert!(plan.packages.contains("acacia-rendering"));
    assert!(plan.packages.contains("acacia-rendering2d"));
    assert!(!plan.packages.contains("acacia-rendering3d"));
    assert_eq!(plan.manifest.mode, "2d");
    let features = editor_cargo_features_for_packages(&plan.packages);
    assert!(features.contains(&"editor-package-acacia-rendering2d".to_string()));
    assert!(!features.contains(&"editor-package-acacia-rendering3d".to_string()));
}

#[test]
fn editor_build_plan_resolves_custom_ui_package() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let profile_root = editor_build_profile_root(&workspace);

    let plan = resolve_editor_build_plan(&profile_root, "acacia-ui").unwrap();

    assert_eq!(plan.source, "custom");
    assert_eq!(plan.mode, "custom");
    assert_eq!(plan.profile_name, None);
    assert!(!plan.packages.contains("acacia-editor"));
    assert!(plan.packages.contains("acacia-rendering"));
    assert!(plan.packages.contains("acacia-ui"));
    assert!(!plan.packages.contains("acacia-rendering2d"));
    assert!(plan.bundle_artifacts.contains(&BundleArtifact::Cli));
    assert!(plan
        .bundle_artifacts
        .contains(&BundleArtifact::ManagedEngine));
    assert!(!plan
        .bundle_artifacts
        .contains(&BundleArtifact::ManagedEditor));
    assert!(!plan.bundle_artifacts.contains(&BundleArtifact::EditorShell));
    assert!(!plan.bundle_artifacts.contains(&BundleArtifact::Launcher));
    let features = editor_cargo_features_for_packages(&plan.packages);
    assert!(features.contains(&"editor-package-acacia-rendering".to_string()));
    assert!(features.contains(&"editor-package-acacia-ui".to_string()));
    assert!(!features.contains(&"editor-package-acacia-rendering2d".to_string()));
}

#[test]
fn editor_build_plan_resolves_package_lists() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let profile_root = editor_build_profile_root(&workspace);

    let plan = resolve_editor_build_plan(&profile_root, "acacia-rendering2d,acacia-ui").unwrap();

    assert_eq!(plan.source, "custom");
    assert_eq!(plan.mode, "custom");
    assert_eq!(plan.profile_name, None);
    assert!(!plan.packages.contains("acacia-editor"));
    assert!(plan.packages.contains("acacia-rendering2d"));
    assert!(plan.packages.contains("acacia-ui"));
    assert!(!plan.packages.contains("acacia-rendering3d"));
    assert!(!plan
        .bundle_artifacts
        .contains(&BundleArtifact::ManagedEditor));
    assert!(!plan.bundle_artifacts.contains(&BundleArtifact::EditorShell));
    assert!(!plan.bundle_artifacts.contains(&BundleArtifact::Launcher));
}

#[test]
fn editor_build_plan_resolves_explicit_editor_package_lists() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let profile_root = editor_build_profile_root(&workspace);

    let plan =
        resolve_editor_build_plan(&profile_root, "acacia-editor,acacia-rendering2d,acacia-ui")
            .unwrap();

    assert_eq!(plan.source, "custom");
    assert_eq!(plan.mode, "custom");
    assert_eq!(plan.profile_name, None);
    assert!(plan.packages.contains("acacia-editor"));
    assert!(plan.packages.contains("acacia-rendering2d"));
    assert!(plan.packages.contains("acacia-ui"));
    assert!(!plan.packages.contains("acacia-rendering3d"));
    assert!(plan
        .bundle_artifacts
        .contains(&BundleArtifact::ManagedEditor));
    assert!(plan.bundle_artifacts.contains(&BundleArtifact::EditorShell));
    assert!(plan.bundle_artifacts.contains(&BundleArtifact::Launcher));
}

#[test]
fn editor_build_plan_rejects_unknown_selection() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let profile_root = editor_build_profile_root(&workspace);

    let err = resolve_editor_build_plan(&profile_root, "does-not-exist").unwrap_err();

    assert!(err.contains("was not found"));
}

#[test]
fn fast_tier_is_a_baseline_repository_gate() {
    let steps = fast_steps();
    assert!(steps.iter().any(|step| step.name == "rustfmt check"));
    let line_cap = steps
        .iter()
        .find(|step| step.name == "source line cap check")
        .expect("fast verification must enforce the source line cap");
    assert_eq!(line_cap.program, "cargo");
    assert_eq!(
        line_cap.args,
        vec!["run", "-p", "acacia-dev", "--", "check", "line-cap"]
    );
    assert_eq!(
        line_cap.kind,
        StepKind::HostRequired(HostPlatform::UnixDesktop)
    );
    let unsafe_budget = steps
        .iter()
        .find(|step| step.name == "unsafe keyword budget check")
        .expect("fast verification must enforce the per-crate unsafe budget");
    assert_eq!(unsafe_budget.program, "cargo");
    assert_eq!(
        unsafe_budget.args,
        vec!["run", "-p", "acacia-dev", "--", "unsafe-budget"]
    );
    assert_eq!(
        unsafe_budget.kind,
        StepKind::HostRequired(HostPlatform::UnixDesktop)
    );
    let complexity = steps
        .iter()
        .find(|step| step.name == "source cyclomatic complexity check")
        .expect("fast verification must enforce the cyclomatic complexity ceiling");
    assert_eq!(complexity.program, "cargo");
    assert_eq!(
        complexity.args,
        vec!["run", "-p", "acacia-dev", "--", "check", "complexity"]
    );
    assert_eq!(
        complexity.kind,
        StepKind::HostRequired(HostPlatform::UnixDesktop)
    );
    assert!(steps
        .iter()
        .any(|step| step.name == "editor baseline clippy"));
    let game_cli_clippy = steps
        .iter()
        .find(|step| step.name == "game CLI baseline clippy")
        .expect("fast verification must lint the cross-platform game CLI");
    assert_eq!(game_cli_clippy.kind, StepKind::Command);
    let game_args = crate::warnings::arguments(game_cli_clippy.args[0]);
    assert!(game_args.iter().any(|arg| arg == "acacia-cli"));
    assert!(!game_args.iter().any(|arg| arg == "acacia-dev"));
    let dev_clippy = steps
        .iter()
        .find(|step| step.name == "dev tooling baseline clippy")
        .expect("fast verification must lint the dev tooling on its supported hosts");
    assert_eq!(
        dev_clippy.kind,
        StepKind::HostRequired(HostPlatform::UnixDesktop)
    );
    let dev_args = crate::warnings::arguments(dev_clippy.args[0]);
    assert!(dev_args.iter().any(|arg| arg == "acacia-dev"));
    assert!(!dev_args.iter().any(|arg| arg == "acacia-cli"));
    assert!(steps
        .iter()
        .any(|step| step.name == "editor crate unit and integration tests"));
    assert!(steps
        .iter()
        .any(|step| step.name == "editor runtime ordinary tests"));
    assert!(steps.iter().any(|step| step.name == "ECS ordinary tests"));
    for id in [
        "fast.script-rs-tests",
        "fast.script-rs-parallel-tests",
        "fast.script-rs-doc-tests",
    ] {
        assert!(steps.iter().any(|step| step.id.as_str() == id));
    }
    let editor_shell = steps
        .iter()
        .find(|step| step.name == "editor shell unit tests")
        .expect("fast verification must exercise editor shell unit tests");
    // The concurrent scheduler overlaps steps that share one cargo target
    // directory, so a step's wall time includes queueing on cargo's
    // artifact-directory lock behind its neighbours. The shell budget is the
    // tier's largest because serial tests and that queue time stack.
    assert_eq!(editor_shell.timeout, Duration::from_secs(1_800));
    let managed_engine = steps
        .iter()
        .find(|step| step.name == "C# Engine tests")
        .expect("fast verification must exercise managed engine tests");
    assert!(managed_engine
        .env
        .contains(&("ACACIA_REQUIRE_NATIVE_FFI", "1")));
    assert!(
        !managed_engine.cache_eligible() && !managed_engine.no_cache,
        "native FFI qualification must execute on every green gate run"
    );
    let browser_network = steps
        .iter()
        .find(|step| step.name == "C# Engine browser network contract tests")
        .expect("fast verification must exercise browser network contracts");
    assert_eq!(browser_network.program, "dotnet");
    assert!(browser_network.args.contains(&"-p:AcaciaBrowser=true"));
    assert!(browser_network
        .args
        .contains(&"FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_"));
    assert!(steps
        .iter()
        .any(|step| step.name == "managed package composition contract"));
    let managed_editor = steps
        .iter()
        .find(|step| step.name == "C# Editor tests")
        .expect("fast verification must exercise managed editor tests");
    assert_eq!(
        managed_editor.kind,
        StepKind::HostRequired(HostPlatform::UnixDesktop)
    );
    assert!(
        !managed_editor.cache_eligible() && !managed_editor.no_cache,
        "the managed editor suite's nested native build must execute on every green gate run"
    );
    assert_eq!(managed_editor.timeout, Duration::from_secs(900));
    let tool_restore = steps
        .iter()
        .position(|step| step.name == "pinned dotnet tool restore")
        .expect("fast verification must restore pinned dotnet tools");
    let managed_weaver = steps
        .iter()
        .position(|step| step.name == "C# Weaver tests")
        .expect("fast verification must exercise managed weaver tests");
    assert!(tool_restore < managed_weaver);
    assert!(steps[tool_restore].no_cache);
    assert_eq!(steps[tool_restore].args, vec!["tool", "restore"]);
    assert!(steps[managed_weaver]
        .env
        .contains(&("ACACIA_REQUIRE_ILVERIFY", "1")));
    assert!(
        !steps[managed_weaver].cache_eligible() && !steps[managed_weaver].no_cache,
        "IL verification must execute on every green gate run"
    );
    for name in [
        "dev runner unit tests",
        "generated FFI binding consistency",
        "engine package catalog consistency",
    ] {
        let step = steps
            .iter()
            .find(|step| step.name == name)
            .unwrap_or_else(|| panic!("fast verification must contain {name}"));
        assert_eq!(step.kind, StepKind::HostRequired(HostPlatform::UnixDesktop));
    }
}

#[test]
fn generated_csharp_files_walks_subfolders_and_skips_build_output() {
    let root = std::env::temp_dir().join(format!("acacia-dev-gcs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let nested = root.join("Timeline/Generated");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::create_dir_all(root.join("obj/Debug")).unwrap();
    std::fs::write(root.join("NativeMethods.g.cs"), "").unwrap();
    std::fs::write(root.join("HandWritten.cs"), "").unwrap();
    std::fs::write(nested.join("TrackTypeIds.g.cs"), "").unwrap();
    std::fs::write(root.join("obj/Debug/Stale.g.cs"), "").unwrap();

    let files = generated_csharp_files(&root).unwrap();

    assert_eq!(
        files,
        vec![
            PathBuf::from("NativeMethods.g.cs"),
            PathBuf::from("Timeline/Generated/TrackTypeIds.g.cs"),
        ]
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn generated_csharp_drift_reports_a_missing_committed_file() {
    let temp = tempfile::tempdir().unwrap();
    let committed = temp.path().join("committed");
    let generated = temp.path().join("generated");
    std::fs::create_dir_all(&committed).unwrap();
    std::fs::create_dir_all(generated.join("Timeline/Generated")).unwrap();
    std::fs::write(
        generated.join("Timeline/Generated/TrackTypeIds.g.cs"),
        "generated",
    )
    .unwrap();

    let drift = generated_csharp_drift(&committed, &generated).unwrap();

    assert_eq!(
        drift,
        vec![format!(
            "{} (missing)",
            committed
                .join("Timeline/Generated/TrackTypeIds.g.cs")
                .display()
        )]
    );
}

#[test]
fn generated_csharp_drift_reports_a_no_longer_emitted_file() {
    let temp = tempfile::tempdir().unwrap();
    let committed = temp.path().join("committed");
    let generated = temp.path().join("generated");
    std::fs::create_dir_all(&committed).unwrap();
    std::fs::create_dir_all(&generated).unwrap();
    std::fs::write(committed.join("Stale.g.cs"), "stale").unwrap();

    let drift = generated_csharp_drift(&committed, &generated).unwrap();

    assert_eq!(
        drift,
        vec![format!(
            "{} (not emitted by acacia-bindgen)",
            committed.join("Stale.g.cs").display()
        )]
    );
}

#[test]
fn generated_csharp_drift_reports_content_mismatch() {
    let temp = tempfile::tempdir().unwrap();
    let committed = temp.path().join("committed");
    let generated = temp.path().join("generated");
    std::fs::create_dir_all(&committed).unwrap();
    std::fs::create_dir_all(&generated).unwrap();
    std::fs::write(committed.join("NativeMethods.g.cs"), "committed").unwrap();
    std::fs::write(generated.join("NativeMethods.g.cs"), "generated").unwrap();

    let drift = generated_csharp_drift(&committed, &generated).unwrap();

    assert_eq!(
        drift,
        vec![format!(
            "{} (content differs)",
            committed.join("NativeMethods.g.cs").display()
        )]
    );
}

#[test]
fn engine_weave_target_tracks_weaver_tool_as_an_incremental_input() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let project =
        std::fs::read_to_string(workspace.join("dotnet/Acacia/Engine/Acacia.Engine.csproj"))
            .unwrap();

    assert!(project.contains("Inputs=\"@(IntermediateAssembly);@(AcaciaWeaverTool)\""));
}

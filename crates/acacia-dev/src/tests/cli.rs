#[test]
fn parses_verify_tiers() {
    assert_eq!(VerifyTier::parse("fast").unwrap(), VerifyTier::Fast);
    assert_eq!(VerifyTier::parse("replay").unwrap(), VerifyTier::Replay);
    assert_eq!(
        VerifyTier::parse("route-schema").unwrap(),
        VerifyTier::Replay
    );
    assert_eq!(VerifyTier::parse("ui-doc").unwrap(), VerifyTier::UiDoc);
    assert_eq!(VerifyTier::parse("ui-document").unwrap(), VerifyTier::UiDoc);
    assert_eq!(VerifyTier::parse("input").unwrap(), VerifyTier::Input);
    assert_eq!(VerifyTier::parse("play-input").unwrap(), VerifyTier::Input);
    assert_eq!(VerifyTier::parse("viewport").unwrap(), VerifyTier::Viewport);
    assert_eq!(VerifyTier::parse("canvas").unwrap(), VerifyTier::Viewport);
    assert_eq!(VerifyTier::parse("tilemap").unwrap(), VerifyTier::Tilemap);
    assert_eq!(VerifyTier::parse("physics").unwrap(), VerifyTier::Physics);
    assert_eq!(VerifyTier::parse("physics2d").unwrap(), VerifyTier::Physics);
    assert_eq!(VerifyTier::parse("physics3d").unwrap(), VerifyTier::Physics);
    assert_eq!(
        VerifyTier::parse("gpu-runtime").unwrap(),
        VerifyTier::GpuRuntime
    );
    assert_eq!(
        VerifyTier::parse("readback-gpu").unwrap(),
        VerifyTier::GpuReadback
    );
    assert_eq!(
        VerifyTier::parse("shell-gpu").unwrap(),
        VerifyTier::GpuShell
    );
    assert_eq!(
        VerifyTier::parse("verify-ui-linux").unwrap(),
        VerifyTier::UiLinux
    );
    assert_eq!(VerifyTier::parse("linux-ui").unwrap(), VerifyTier::UiLinux);
    assert_eq!(VerifyTier::parse("ui-mac").unwrap(), VerifyTier::UiMac);
    assert_eq!(VerifyTier::parse("macos-ui").unwrap(), VerifyTier::UiMac);
    assert_eq!(VerifyTier::parse("dogfood").unwrap(), VerifyTier::Dogfood);
    assert_eq!(
        VerifyTier::parse("dogfood-runtime").unwrap(),
        VerifyTier::DogfoodRuntime
    );
    assert_eq!(
        VerifyTier::parse("chess-runtime").unwrap(),
        VerifyTier::DogfoodRuntime
    );
    assert_eq!(
        VerifyTier::parse("build-matrix").unwrap(),
        VerifyTier::BuildMatrix
    );
    assert_eq!(
        VerifyTier::parse("player-builds").unwrap(),
        VerifyTier::BuildMatrix
    );
    assert_eq!(
        VerifyTier::parse("device-smoke").unwrap(),
        VerifyTier::DeviceSmoke
    );
    assert_eq!(
        VerifyTier::parse("sim-smoke").unwrap(),
        VerifyTier::DeviceSmoke
    );
    assert_eq!(VerifyTier::parse("macos").unwrap(), VerifyTier::Mac);
    assert_eq!(VerifyTier::parse("linux").unwrap(), VerifyTier::Linux);
    assert_eq!(VerifyTier::parse("android").unwrap(), VerifyTier::Android);
    assert_eq!(VerifyTier::parse("all").unwrap(), VerifyTier::AllAvailable);
    assert_eq!(
        VerifyTier::parse("all-available").unwrap(),
        VerifyTier::AllAvailable
    );
    assert_eq!(
        VerifyTier::parse("all-strict").unwrap(),
        VerifyTier::AllStrict
    );
}

#[test]
fn parses_verify_runner_options() {
    let options = VerifyOptions::parse(vec![
        "editor".into(),
        "--json".into(),
        "--keep-going".into(),
        "--only".into(),
        "snapshot".into(),
        "--skip=slow".into(),
        "--timeout=7".into(),
        "--log-dir".into(),
        "target/custom-logs".into(),
    ])
    .unwrap();

    assert_eq!(options.tier, VerifyTier::Editor);
    assert!(options.json);
    assert!(options.keep_going);
    assert_eq!(options.only, vec!["snapshot"]);
    assert_eq!(options.skip, vec!["slow"]);
    assert_eq!(options.timeout_override, Some(Duration::from_secs(7)));
    assert_eq!(options.log_dir, Some(PathBuf::from("target/custom-logs")));
}

#[test]
fn rejects_bad_verify_runner_options() {
    assert!(VerifyOptions::parse(vec!["--timeout=0".into()]).is_err());
    assert!(VerifyOptions::parse(vec!["--timeout".into()]).is_err());
    assert!(VerifyOptions::parse(vec!["--only".into()]).is_err());
    assert!(VerifyOptions::parse(vec!["--log-dir".into()]).is_err());
}

#[test]
fn parses_editor_build_plan_options() {
    let options = EditorBuildPlanOptions::parse(vec![
        "--engine-profile=2d".into(),
        "--manifest-out".into(),
        "target/editor-package-build.json".into(),
        "--shell".into(),
    ])
    .unwrap();

    assert_eq!(options.engine_profile, "2d");
    assert_eq!(
        options.manifest_out,
        Some(PathBuf::from("target/editor-package-build.json"))
    );
    assert_eq!(options.format, EditorBuildPlanFormat::Shell);
}

#[test]
fn parses_engine_package_sync_options() {
    let check = EnginePackageSyncOptions::parse(vec!["--check".into()]).unwrap();
    assert!(!check.write);
    assert!(!check.json);

    let write = EnginePackageSyncOptions::parse(vec!["--write".into(), "--json".into()]).unwrap();
    assert!(write.write);
    assert!(write.json);
    assert!(EnginePackageSyncOptions::parse(vec!["--bogus".into()]).is_err());
}

#[test]
fn build_bundle_dispatch_prints_help_without_building() {
    assert!(run(vec!["build-bundle".into(), "--help".into()]).is_ok());
}

#[test]
fn editor_build_plan_resolves_named_toml_profile() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let profile_root = editor_build_profile_root(&workspace);

    let plan = resolve_editor_build_plan(&profile_root, "2d").unwrap();

    assert_eq!(plan.source, "profile");
    assert_eq!(plan.mode, "2d");
    assert_eq!(plan.profile_name, Some("2D Editor".to_string()));
    assert!(plan.packages.contains("acacia-render"));
    assert!(plan.packages.contains("acacia-render2d"));
    assert!(!plan.packages.contains("acacia-render3d"));
    assert_eq!(plan.manifest.mode, "2d");
    let features = editor_cargo_features_for_packages(&plan.packages);
    assert!(features.contains(&"editor-package-acacia-render2d".to_string()));
    assert!(!features.contains(&"editor-package-acacia-render3d".to_string()));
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
    assert!(plan.packages.contains("acacia-render"));
    assert!(plan.packages.contains("acacia-ui"));
    assert!(!plan.packages.contains("acacia-render2d"));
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
    assert!(features.contains(&"editor-package-acacia-render".to_string()));
    assert!(features.contains(&"editor-package-acacia-ui".to_string()));
    assert!(!features.contains(&"editor-package-acacia-render2d".to_string()));
}

#[test]
fn editor_build_plan_resolves_package_lists() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let profile_root = editor_build_profile_root(&workspace);

    let plan = resolve_editor_build_plan(&profile_root, "acacia-render2d,acacia-ui").unwrap();

    assert_eq!(plan.source, "custom");
    assert_eq!(plan.mode, "custom");
    assert_eq!(plan.profile_name, None);
    assert!(!plan.packages.contains("acacia-editor"));
    assert!(plan.packages.contains("acacia-render2d"));
    assert!(plan.packages.contains("acacia-ui"));
    assert!(!plan.packages.contains("acacia-render3d"));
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

    let plan = resolve_editor_build_plan(&profile_root, "acacia-editor,acacia-render2d,acacia-ui")
        .unwrap();

    assert_eq!(plan.source, "custom");
    assert_eq!(plan.mode, "custom");
    assert_eq!(plan.profile_name, None);
    assert!(plan.packages.contains("acacia-editor"));
    assert!(plan.packages.contains("acacia-render2d"));
    assert!(plan.packages.contains("acacia-ui"));
    assert!(!plan.packages.contains("acacia-render3d"));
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
    assert!(steps
        .iter()
        .any(|step| step.name == "editor baseline clippy"));
    assert!(steps
        .iter()
        .any(|step| step.name == "editor crate unit and integration tests"));
    assert!(steps
        .iter()
        .any(|step| step.name == "editor runtime ordinary tests"));
    assert!(steps
        .iter()
        .any(|step| step.name == "editor shell unit tests"));
    assert!(steps.iter().any(|step| step.name == "C# Engine tests"));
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
        .any(|step| step.name == "C# Engine package surface verification"));
    assert!(steps.iter().any(|step| step.name == "C# Editor tests"));
    assert!(steps.iter().any(|step| step.name == "C# Weaver tests"));
    assert!(steps
        .iter()
        .any(|step| step.name == "generated FFI binding consistency"));
    assert!(steps
        .iter()
        .any(|step| step.name == "engine package catalog consistency"));
}

#[test]
fn engine_weave_target_tracks_weaver_tool_as_an_incremental_input() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let project =
        std::fs::read_to_string(workspace.join("dotnet/Acacia/Engine/Acacia.Engine.csproj"))
            .unwrap();

    assert!(project.contains("Inputs=\"@(IntermediateAssembly);@(AcaciaWeaverTool)\""));
}

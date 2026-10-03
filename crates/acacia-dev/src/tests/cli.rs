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

#[test]
fn parses_actions_options() {
    let options = ActionOptions::parse(vec!["--coverage".into(), "--json".into()]).unwrap();
    assert!(options.coverage);
    assert!(options.json);

    let help = ActionOptions::parse(vec!["--help".into()]).unwrap();
    assert!(help.help);

    let error = ActionOptions::parse(vec!["--bad".into()]).unwrap_err();
    assert_eq!(error, "check actions: unexpected argument '--bad' found");
    assert!(!error.contains("Usage:"));
    assert!(ActionOptions::parse(vec!["--help".into(), "--bad".into()]).is_err());
}

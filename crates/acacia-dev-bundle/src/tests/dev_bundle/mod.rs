use super::*;

#[test]
fn bundle_stage_lock_serializes_shared_output_paths() {
    let temp = tempfile::tempdir().unwrap();
    let first = BundleStageLock::acquire(temp.path()).unwrap();

    let error = BundleStageLock::acquire(temp.path()).unwrap_err();

    assert!(error.contains("another Acacia bundle build owns"));
    drop(first);
    BundleStageLock::acquire(temp.path()).unwrap();
}

#[test]
fn packaging_options_reject_ignored_signing_flags() {
    let without_package = BuildBundleOptions::parse(vec![
        "full".to_string(),
        "--signing-identity=Developer ID Application: Acacia".to_string(),
    ])
    .unwrap();
    assert!(
        validate_packaging_options(&without_package, HostPlatform::MacOs, true)
            .unwrap_err()
            .contains("require --package")
    );

    let linux = BuildBundleOptions::parse(vec![
        "full".to_string(),
        "--package".to_string(),
        "--signing-identity=Developer ID Application: Acacia".to_string(),
    ])
    .unwrap();
    assert!(
        validate_packaging_options(&linux, HostPlatform::Linux, true,)
            .unwrap_err()
            .contains("only valid for headed macOS")
    );
}

#[test]
fn packaging_options_reject_unsupported_macos_headless_package() {
    let options =
        BuildBundleOptions::parse(vec!["full".to_string(), "--package".to_string()]).unwrap();

    assert!(
        validate_packaging_options(&options, HostPlatform::MacOs, false)
            .unwrap_err()
            .contains("not supported for headless macOS")
    );
}

#[test]
fn packaging_options_require_real_identity_for_notarization() {
    let options = BuildBundleOptions::parse(vec![
        "full".to_string(),
        "--package".to_string(),
        "--notarize-profile=acacia-notary".to_string(),
    ])
    .unwrap();

    assert!(
        validate_packaging_options(&options, HostPlatform::MacOs, true)
            .unwrap_err()
            .contains("non-ad-hoc --signing-identity")
    );
}

#[test]
fn packaging_options_accept_supported_targets() {
    let options =
        BuildBundleOptions::parse(vec!["full".to_string(), "--package".to_string()]).unwrap();

    validate_packaging_options(&options, HostPlatform::MacOs, true).unwrap();
    validate_packaging_options(&options, HostPlatform::Linux, false).unwrap();
}

#[test]
fn macos_profile_transition_removes_the_alternate_stage_shape() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let app_dir = root.join("target/dev-app/acacia.app");
    let tree_dir = target_bundle_dir(root, TargetPlatform::MacOs);
    std::fs::create_dir_all(&app_dir).unwrap();
    std::fs::create_dir_all(&tree_dir).unwrap();

    remove_alternate_macos_stage(root, &app_dir, TargetPlatform::MacOs, true).unwrap();
    assert!(app_dir.is_dir());
    assert!(!tree_dir.exists());

    std::fs::create_dir_all(&tree_dir).unwrap();
    remove_alternate_macos_stage(root, &app_dir, TargetPlatform::MacOs, false).unwrap();
    assert!(!app_dir.exists());
    assert!(tree_dir.is_dir());
}

#[test]
fn target_bundle_dir_is_target_specific() {
    let root = std::path::Path::new("/repo");

    assert_eq!(
        target_bundle_dir(root, TargetPlatform::Fedora),
        root.join("target/dev-bundle/acacia-fedora")
    );
    assert_eq!(
        target_bundle_dir(root, TargetPlatform::MacOs),
        root.join("target/dev-bundle/acacia-macos")
    );
    assert_eq!(
        target_bundle_dir(root, TargetPlatform::SteamOs),
        root.join("target/dev-bundle/acacia-steamos")
    );
    assert_eq!(
        target_bundle_dir(root, TargetPlatform::Ubuntu),
        root.join("target/dev-bundle/acacia-ubuntu")
    );
}

#[test]
fn package_artifact_plan_is_split_from_command_runner() {
    let dev_bundle_src = include_str!("../../dev_bundle.rs");
    let command_runner_src = dev_bundle_src
        .split("#[cfg(test)]")
        .next()
        .expect("dev bundle source prefix");
    let plan_src = include_str!("../../dev_bundle/plan.rs");

    assert!(
        command_runner_src.contains("mod plan;"),
        "dev bundle command runner must register the focused plan module"
    );
    for token in [
        "prepare_bundle_plan",
        "managed_engine_package_defines",
        "editor_cargo_features_for_packages",
    ] {
        assert!(plan_src.contains(token), "plan module must own `{token}`");
    }
    assert!(
        !command_runner_src.contains("managed_engine_package_defines"),
        "dev bundle command runner must not own managed define derivation"
    );
}

#[test]
fn filtered_managed_build_removes_split_network_sources_as_one_package() {
    let root = workspace_root().unwrap();
    let project =
        std::fs::read_to_string(root.join("dotnet/Acacia/Engine/Acacia.Engine.csproj")).unwrap();

    for source in [
        "Networking/AcaciaNet*.cs",
        "Networking/ManagedNetWire.cs",
        "Networking/ManagedWebSocket*.cs",
        "NativeMethodsNet.cs",
        "Networking/NativeNetBackend.cs",
        "Networking/NetBackend.cs",
        "Networking/NetSession*.cs",
        "Networking/NetworkAuthentication*.cs",
        "NetworkingAttributes.cs",
        "Networking/QuicTls.cs",
    ] {
        assert!(
            project.contains(&format!("<Compile Remove=\"{source}\" />")),
            "network package filter must remove {source}"
        );
    }
}

#[test]
fn bundle_plan_custom_editor_package_uses_headed_editor_artifacts() {
    let root = workspace_root().unwrap();

    let plan = prepare_bundle_plan(&root, "test-editor-core", "acacia-editor").unwrap();

    assert!(plan.artifacts.contains(&BundleArtifact::Cli));
    assert!(plan.artifacts.contains(&BundleArtifact::ManagedEngine));
    assert!(plan.artifacts.contains(&BundleArtifact::ManagedEditor));
    assert!(plan.artifacts.contains(&BundleArtifact::EditorShell));
    assert!(plan.artifacts.contains(&BundleArtifact::Launcher));
    assert!(plan
        .cargo_features
        .contains(&"editor-package-acacia-editor".to_string()));
    assert!(!plan
        .cargo_features
        .contains(&"editor-package-acacia-rendering".to_string()));
    assert_eq!(plan.import_features, vec!["acacia-core"]);

    let manifest_text = std::fs::read_to_string(&plan.manifest_path).unwrap();
    let manifest =
        serde_json::from_str::<acacia_engine_packages::EditorPackageBuildManifest>(&manifest_text)
            .unwrap();
    assert_eq!(manifest.mode, "custom");
    assert!(manifest.requested.contains(&"acacia-editor".to_string()));
    assert!(manifest.enabled.contains(&"acacia-editor".to_string()));
    assert!(!manifest.enabled.contains(&"acacia-rendering".to_string()));
}

#[test]
fn cli_only_artifacts_use_build_feature_set() {
    assert_eq!(
        bundle_cargo_args(false, &[], &[BundleArtifact::Cli]),
        vec![
            "build",
            "-p",
            "acacia-cli",
            "--no-default-features",
            "--features",
            "acacia-cli/build"
        ]
    );
}

#[test]
fn headed_artifacts_build_editor_launcher_and_full_cli_together() {
    assert_eq!(
        bundle_cargo_args(
            true,
            &[
                "editor-package-acacia-rendering3d".to_string(),
                "editor-package-acacia-ui".to_string(),
            ],
            &[
                BundleArtifact::Cli,
                BundleArtifact::ManagedEngine,
                BundleArtifact::ManagedEditor,
                BundleArtifact::EditorShell,
                BundleArtifact::Launcher,
            ],
        ),
        vec![
            "build",
            "-p",
            "acacia-editor-shell",
            "-p",
            "acacia-launcher",
            "-p",
            "acacia-cli",
            "--no-default-features",
            "--release",
            "--features",
            "acacia-editor-shell/editor-package-acacia-rendering3d,acacia-editor-shell/editor-package-acacia-ui,acacia-cli/full",
        ]
    );
}

/// The staged macOS `.app` must use the launcher binary itself as its
/// `CFBundleExecutable` (`Contents/MacOS/acacia`), never a generated bash
/// wrapper: a script main executable cannot carry a hardened-runtime
/// signature and the old wrapper's hardcoded `cd "{dev root}"` pinned the
/// app to the build machine. The editor shell is staged only as the nested
/// editor helper app's executable, giving it a distinct macOS identity.
#[cfg(unix)]
#[test]
fn macos_bundle_entry_is_the_launcher_binary_not_a_wrapper_script() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let bin_dir = root.join("target/release");
    std::fs::create_dir_all(&bin_dir).unwrap();
    let launcher_bin = bin_dir.join("acacia-launcher");
    let editor_bin = bin_dir.join("acacia-editor-shell");
    let cli_bin = bin_dir.join("acacia");
    let import_worker_bin = bin_dir.join("acacia-import-worker");
    std::fs::write(&launcher_bin, b"LAUNCHER-MACHO").unwrap();
    std::fs::write(&editor_bin, b"EDITOR-SHELL").unwrap();
    std::fs::write(&cli_bin, b"CLI").unwrap();
    std::fs::write(&import_worker_bin, b"IMPORT-WORKER").unwrap();
    std::fs::create_dir_all(root.join("samples")).unwrap();
    let manifest_path = root.join("editor-package-build.json");
    std::fs::write(&manifest_path, b"{}").unwrap();
    let app_dir = root.join("target/dev-app/acacia.app");
    let stale_macos_dir = app_dir.join("Contents/MacOS");
    std::fs::create_dir_all(&stale_macos_dir).unwrap();
    std::fs::write(stale_macos_dir.join("acacia-editor"), b"OLD-DISPATCHER").unwrap();
    std::fs::write(
        stale_macos_dir.join("acacia-launcher-bin"),
        b"OLD-WRAPPER-TARGET",
    )
    .unwrap();

    stage_macos_acacia_bundle(
        &app_dir,
        AcaciaBundleStage {
            root,
            launcher_bin: &launcher_bin,
            editor_bin: &editor_bin,
            cli_bin: &cli_bin,
            import_worker_bin: &import_worker_bin,
            dotnet_config: "Debug",
            manifest_path: &manifest_path,
            artifacts: &[],
        },
    )
    .unwrap();

    let macos_dir = app_dir.join("Contents/MacOS");
    let entry = macos_dir.join("acacia");

    // The entry is the staged launcher binary (a real Mach-O reached via
    // symlink), not a written script file.
    let entry_meta = std::fs::symlink_metadata(&entry).unwrap();
    assert!(
        entry_meta.file_type().is_symlink(),
        "the app entry must be staged as the launcher binary, not written as a script"
    );
    assert_eq!(std::fs::read_link(&entry).unwrap(), launcher_bin);
    let entry_bytes = std::fs::read(&entry).unwrap();
    assert_eq!(entry_bytes, b"LAUNCHER-MACHO");
    assert!(
        !entry_bytes.starts_with(b"#!"),
        "the app entry must not be a shell script"
    );

    // The obsolete wrapper indirection target must be gone.
    assert!(
        !macos_dir.join("acacia-launcher-bin").exists(),
        "the wrapper's `acacia-launcher-bin` exec target must no longer be staged"
    );

    // The redundant `acacia-editor` dispatcher binary must no longer be
    // staged: the launcher is the sole front door and spawns the editor
    // shell directly.
    assert!(
        !macos_dir.join("acacia-editor").exists(),
        "the removed `acacia-editor` dispatcher binary must not be staged"
    );

    // The launcher alias and full CLI remain siblings of the outer entry.
    assert_eq!(
        std::fs::read_link(macos_dir.join("acacia-launcher")).unwrap(),
        launcher_bin
    );
    assert!(
        !macos_dir.join("acacia-editor-shell").exists(),
        "the editor shell must not remain a bare child of the launcher bundle"
    );
    assert_eq!(
        std::fs::read_link(macos_editor_helper_executable_path(&app_dir)).unwrap(),
        editor_bin
    );
    assert_eq!(
        std::fs::read_link(macos_dir.join("acacia-cli")).unwrap(),
        cli_bin
    );
    assert_eq!(
        std::fs::read_link(macos_dir.join("acacia-import-worker")).unwrap(),
        import_worker_bin
    );

    // The manifest and samples land under Contents/Resources, where the
    // launcher and editor resolve them relative to current_exe.
    assert!(app_dir
        .join("Contents/Resources/editor-package-build.json")
        .is_file());
    assert!(app_dir.join("Contents/Resources/samples").is_dir());

    // CFBundleExecutable must name that entry.
    let plist = std::fs::read_to_string(app_dir.join("Contents/Info.plist")).unwrap();
    assert!(plist.contains("<key>CFBundleExecutable</key>"));
    assert!(plist.contains("<string>acacia</string>"));
}

/// The Linux `bin/` layout stages the real CLI (`acacia`), the launcher
/// (`acacia-launcher`), and the editor shell (`acacia-editor-shell`) as
/// siblings, but never the removed `acacia-editor` dispatcher binary.
#[cfg(unix)]
#[test]
fn linux_bundle_stages_no_editor_dispatcher_binary() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let bin_dir = root.join("target/release");
    std::fs::create_dir_all(&bin_dir).unwrap();
    let launcher_bin = bin_dir.join("acacia-launcher");
    let editor_bin = bin_dir.join("acacia-editor-shell");
    let cli_bin = bin_dir.join("acacia");
    let import_worker_bin = bin_dir.join("acacia-import-worker");
    std::fs::write(&launcher_bin, b"LAUNCHER").unwrap();
    std::fs::write(&editor_bin, b"EDITOR-SHELL").unwrap();
    std::fs::write(&cli_bin, b"CLI").unwrap();
    std::fs::write(&import_worker_bin, b"IMPORT-WORKER").unwrap();
    std::fs::create_dir_all(root.join("samples")).unwrap();
    let manifest_path = root.join("editor-package-build.json");
    std::fs::write(&manifest_path, b"{}").unwrap();
    let bundle_dir = root.join("target/dev-bundle/acacia-fedora");
    let stale_bin = bundle_dir.join("bin");
    std::fs::create_dir_all(&stale_bin).unwrap();
    std::fs::write(stale_bin.join("acacia-editor"), b"OLD-DISPATCHER").unwrap();

    stage_linux_acacia_bundle(
        &bundle_dir,
        AcaciaBundleStage {
            root,
            launcher_bin: &launcher_bin,
            editor_bin: &editor_bin,
            cli_bin: &cli_bin,
            import_worker_bin: &import_worker_bin,
            dotnet_config: "Debug",
            manifest_path: &manifest_path,
            artifacts: &[],
        },
    )
    .unwrap();

    let staged_bin = bundle_dir.join("bin");
    assert_eq!(
        std::fs::read_link(staged_bin.join("acacia")).unwrap(),
        cli_bin
    );
    assert_eq!(
        std::fs::read_link(staged_bin.join("acacia-launcher")).unwrap(),
        launcher_bin
    );
    assert_eq!(
        std::fs::read_link(staged_bin.join("acacia-editor-shell")).unwrap(),
        editor_bin
    );
    assert_eq!(
        std::fs::read_link(staged_bin.join("acacia-import-worker")).unwrap(),
        import_worker_bin
    );

    // The removed dispatcher binary must not be staged.
    assert!(
        !staged_bin.join("acacia-editor").exists(),
        "the removed `acacia-editor` dispatcher binary must not be staged"
    );
}

/// CLI-staging invariant, plan layer: the named `headless` engine profile
/// deterministically resolves to a CLI-only bundle plan — no editor,
/// launcher, or managed-editor artifacts, so it routes to the headless
/// `stage_cli_bundle` path rather than a headed app. The default `full`
/// profile keeps its editor and launcher artifacts. Both flavors stage the
/// CLI: staging the full CLI toolchain is a core-package invariant every
/// bundle flavor upholds.
#[test]
fn headless_and_full_engine_profiles_both_stage_the_cli() {
    let root = workspace_root().unwrap();

    let headless = prepare_bundle_plan(&root, "test-headless", "headless").unwrap();
    assert!(
        headless.artifacts.contains(&BundleArtifact::Cli),
        "the headless bundle must stage the CLI"
    );
    assert!(
        !requires_headed_app(&headless.artifacts),
        "the headless profile must not produce a headed app"
    );
    assert!(!headless.artifacts.contains(&BundleArtifact::EditorShell));
    assert!(!headless.artifacts.contains(&BundleArtifact::Launcher));
    assert!(!headless.artifacts.contains(&BundleArtifact::ManagedEditor));

    let full = prepare_bundle_plan(&root, "test-full", "full").unwrap();
    assert!(
        full.artifacts.contains(&BundleArtifact::Cli),
        "the full bundle must also stage the CLI"
    );
    assert!(requires_headed_app(&full.artifacts));
    assert!(full.artifacts.contains(&BundleArtifact::EditorShell));
    assert!(full.artifacts.contains(&BundleArtifact::Launcher));
}

/// CLI-staging invariant, staging layer (full profile, macOS): the headed
/// `.app` always stages the full CLI as `Contents/MacOS/acacia-cli`, the
/// sibling binary the editor's File>Build resolves relative to its entry.
#[cfg(unix)]
#[test]
fn full_profile_macos_bundle_always_stages_the_full_cli() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let bin_dir = root.join("target/release");
    std::fs::create_dir_all(&bin_dir).unwrap();
    let launcher_bin = bin_dir.join("acacia-launcher");
    let editor_bin = bin_dir.join("acacia-editor-shell");
    let cli_bin = bin_dir.join("acacia");
    let import_worker_bin = bin_dir.join("acacia-import-worker");
    std::fs::write(&launcher_bin, b"LAUNCHER").unwrap();
    std::fs::write(&editor_bin, b"EDITOR-SHELL").unwrap();
    std::fs::write(&cli_bin, b"CLI").unwrap();
    std::fs::write(&import_worker_bin, b"IMPORT-WORKER").unwrap();
    std::fs::create_dir_all(root.join("samples")).unwrap();
    let manifest_path = root.join("editor-package-build.json");
    std::fs::write(&manifest_path, b"{}").unwrap();
    let app_dir = root.join("target/dev-app/acacia.app");

    stage_macos_acacia_bundle(
        &app_dir,
        AcaciaBundleStage {
            root,
            launcher_bin: &launcher_bin,
            editor_bin: &editor_bin,
            cli_bin: &cli_bin,
            import_worker_bin: &import_worker_bin,
            dotnet_config: "Debug",
            manifest_path: &manifest_path,
            artifacts: &[],
        },
    )
    .unwrap();

    let cli_entry = app_dir.join("Contents/MacOS/acacia-cli");
    assert!(
        std::fs::symlink_metadata(&cli_entry)
            .unwrap()
            .file_type()
            .is_symlink(),
        "the full macOS bundle must stage the CLI"
    );
    assert_eq!(std::fs::read_link(&cli_entry).unwrap(), cli_bin);
    assert_eq!(std::fs::read(&cli_entry).unwrap(), b"CLI");
}

/// CLI-staging invariant, staging layer (full profile, Linux): the headed
/// `bin/` layout always stages the real CLI as `bin/acacia`.
#[cfg(unix)]
#[test]
fn full_profile_linux_bundle_always_stages_the_full_cli() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let bin_dir = root.join("target/release");
    std::fs::create_dir_all(&bin_dir).unwrap();
    let launcher_bin = bin_dir.join("acacia-launcher");
    let editor_bin = bin_dir.join("acacia-editor-shell");
    let cli_bin = bin_dir.join("acacia");
    let import_worker_bin = bin_dir.join("acacia-import-worker");
    std::fs::write(&launcher_bin, b"LAUNCHER").unwrap();
    std::fs::write(&editor_bin, b"EDITOR-SHELL").unwrap();
    std::fs::write(&cli_bin, b"CLI").unwrap();
    std::fs::write(&import_worker_bin, b"IMPORT-WORKER").unwrap();
    std::fs::create_dir_all(root.join("samples")).unwrap();
    let manifest_path = root.join("editor-package-build.json");
    std::fs::write(&manifest_path, b"{}").unwrap();
    let bundle_dir = root.join("target/dev-bundle/acacia-fedora");

    stage_linux_acacia_bundle(
        &bundle_dir,
        AcaciaBundleStage {
            root,
            launcher_bin: &launcher_bin,
            editor_bin: &editor_bin,
            cli_bin: &cli_bin,
            import_worker_bin: &import_worker_bin,
            dotnet_config: "Debug",
            manifest_path: &manifest_path,
            artifacts: &[],
        },
    )
    .unwrap();

    let cli_entry = bundle_dir.join("bin/acacia");
    assert!(
        std::fs::symlink_metadata(&cli_entry)
            .unwrap()
            .file_type()
            .is_symlink(),
        "the full Linux bundle must stage the CLI"
    );
    assert_eq!(std::fs::read_link(&cli_entry).unwrap(), cli_bin);
    assert_eq!(std::fs::read(&cli_entry).unwrap(), b"CLI");
}

/// CLI-staging invariant, staging layer (headless profile, both platforms):
/// the headless `stage_cli_bundle` path always stages a build-capable CLI as
/// `bin/acacia` and stages no editor, launcher, dispatcher, or stale headed
/// manifest artifacts. This also exercises an incremental full-to-headless
/// transition without `--clean`.
#[cfg(unix)]
#[test]
fn headless_profile_bundle_stages_the_cli_and_no_editor_artifacts() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let bin_dir = root.join("target/release");
    std::fs::create_dir_all(&bin_dir).unwrap();
    let cli_bin = bin_dir.join("acacia");
    let import_worker_bin = bin_dir.join("acacia-import-worker");
    std::fs::write(&cli_bin, b"CLI").unwrap();
    std::fs::write(&import_worker_bin, b"IMPORT-WORKER").unwrap();
    std::fs::create_dir_all(root.join("samples")).unwrap();
    let bundle_dir = root.join("target/dev-bundle/acacia-fedora");
    let stale_bin = bundle_dir.join("bin");
    let stale_resources = bundle_dir.join("resources");
    std::fs::create_dir_all(&stale_bin).unwrap();
    std::fs::create_dir_all(&stale_resources).unwrap();
    for stale in ["acacia-launcher", "acacia-editor-shell", "acacia-editor"] {
        std::fs::write(stale_bin.join(stale), b"STALE-HEADED-ARTIFACT").unwrap();
    }
    std::fs::write(
        stale_bin.join("editor-package-build.json"),
        b"STALE-MANIFEST",
    )
    .unwrap();
    std::fs::write(
        stale_resources.join("editor-package-build.json"),
        b"STALE-MANIFEST",
    )
    .unwrap();

    stage_cli_bundle(
        root,
        &bundle_dir,
        &cli_bin,
        &import_worker_bin,
        "Debug",
        &[BundleArtifact::Cli],
    )
    .unwrap();

    let staged_bin = bundle_dir.join("bin");
    let cli_entry = staged_bin.join("acacia");
    assert!(
        std::fs::symlink_metadata(&cli_entry)
            .unwrap()
            .file_type()
            .is_symlink(),
        "the headless bundle must stage the CLI"
    );
    assert_eq!(std::fs::read_link(&cli_entry).unwrap(), cli_bin);
    assert_eq!(std::fs::read(&cli_entry).unwrap(), b"CLI");
    assert_eq!(
        std::fs::read_link(staged_bin.join("acacia-import-worker")).unwrap(),
        import_worker_bin
    );

    for absent in ["acacia-launcher", "acacia-editor-shell", "acacia-editor"] {
        assert!(
            !staged_bin.join(absent).exists(),
            "the headless bundle must not stage the `{absent}` artifact"
        );
    }
    assert!(!staged_bin.join("editor-package-build.json").exists());
    assert!(!bundle_dir
        .join("resources/editor-package-build.json")
        .exists());
    assert!(
        !root.join("target/dev-app/acacia.app").exists(),
        "the headless bundle must not produce a macOS .app"
    );
}

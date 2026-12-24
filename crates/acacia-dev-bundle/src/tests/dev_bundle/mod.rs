use super::*;
use crate::dev_bundle::stage::checkout::engine_checkout;

mod signing;

#[test]
fn bundle_stage_lock_serializes_shared_output_paths() {
    let temp = tempfile::tempdir().unwrap();
    let first = BundleStageLock::acquire(temp.path()).unwrap();

    let error = BundleStageLock::acquire(temp.path()).unwrap_err();

    assert!(matches!(error, BundleError::AcquireStageLock { .. }), "{error}");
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
    assert!(matches!(
        validate_packaging_options(&without_package, HostPlatform::MacOs, true, &Default::default()),
        Err(BundleError::MacosOptionsRequirePackage)
    ));

    let linux = BuildBundleOptions::parse(vec![
        "full".to_string(),
        "--package".to_string(),
        "--signing-identity=Developer ID Application: Acacia".to_string(),
    ])
    .unwrap();
    assert!(matches!(
        validate_packaging_options(&linux, HostPlatform::Linux, true, &Default::default()),
        Err(BundleError::MacosOptionsRequireMacosHost)
    ));
}

#[test]
fn packaging_options_reject_unsupported_macos_headless_package() {
    let options = BuildBundleOptions::parse(vec!["full".to_string(), "--package".to_string()]).unwrap();

    assert!(matches!(
        validate_packaging_options(&options, HostPlatform::MacOs, false, &Default::default()),
        Err(BundleError::HeadlessMacosPackageUnsupported)
    ));
}

#[test]
fn packaging_options_require_real_identity_for_notarization() {
    let options = BuildBundleOptions::parse(vec![
        "full".to_string(),
        "--package".to_string(),
        "--notarize-profile=acacia-notary".to_string(),
    ])
    .unwrap();

    assert!(matches!(
        validate_packaging_options(&options, HostPlatform::MacOs, true, &Default::default()),
        Err(BundleError::NotarizeRequiresNonAdHocIdentity)
    ));
}

#[test]
fn packaging_options_accept_supported_targets() {
    let options = BuildBundleOptions::parse(vec!["full".to_string(), "--package".to_string()]).unwrap();

    validate_packaging_options(&options, HostPlatform::MacOs, true, &Default::default()).unwrap();
    validate_packaging_options(&options, HostPlatform::Linux, false, &Default::default()).unwrap();
}

#[test]
fn macos_profile_transition_removes_the_alternate_stage_shape() {
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path();
    let app_dir = macos_app_dir(output);
    let tree_dir = target_bundle_dir(output, TargetPlatform::MacOS);
    std::fs::create_dir_all(&app_dir).unwrap();
    std::fs::create_dir_all(&tree_dir).unwrap();

    remove_alternate_macos_stage(output, &app_dir, TargetPlatform::MacOS, true).unwrap();
    assert!(app_dir.is_dir());
    assert!(!tree_dir.exists());

    std::fs::create_dir_all(&tree_dir).unwrap();
    remove_alternate_macos_stage(output, &app_dir, TargetPlatform::MacOS, false).unwrap();
    assert!(!app_dir.exists());
    assert!(tree_dir.is_dir());
}

#[test]
fn target_bundle_dir_is_target_specific_under_the_output_root() {
    let output = std::path::Path::new("/cache/engine/0123456789abcdef");

    assert_eq!(
        target_bundle_dir(output, TargetPlatform::Fedora),
        output.join("dev-bundle/acacia-fedora")
    );
    assert_eq!(
        target_bundle_dir(output, TargetPlatform::MacOS),
        output.join("dev-bundle/acacia-macos")
    );
    assert_eq!(
        target_bundle_dir(output, TargetPlatform::SteamOS),
        output.join("dev-bundle/acacia-steamos")
    );
    assert_eq!(
        target_bundle_dir(output, TargetPlatform::Ubuntu),
        output.join("dev-bundle/acacia-ubuntu")
    );
}

#[test]
fn staged_and_intermediate_apps_sit_under_a_noindex_directory() {
    use acacia_build::platform::{BuildProfile, TargetPlatform as BuildTarget};

    // Spotlight registers every app bundle it indexes as a launchable Acacia.
    let output = std::path::Path::new("/cache/engine/0123456789abcdef");
    let mut paths = vec![macos_app_dir(output), package::dmg_source_dir(output)];
    for name in HEADED_APPS {
        for profile in [BuildProfile::Dev, BuildProfile::Release] {
            paths.push(project::application_bundle_dir(
                output,
                name,
                BuildTarget::MacOS,
                profile,
            ));
        }
    }
    for path in paths {
        let skipped = path
            .strip_prefix(output)
            .is_ok_and(|inner| inner.ancestors().any(|dir| dir.extension() == Some("noindex".as_ref())));
        assert!(skipped, "{} would be indexed", path.display());
    }
}

#[test]
fn bundle_plan_custom_editor_package_uses_headed_editor_artifacts() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let output = tempfile::tempdir().unwrap();

    let plan = prepare_bundle_plan(&root, output.path(), "test-custom-acacia-editor", "acacia-editor").unwrap();

    assert_eq!(
        plan.manifest_path,
        output
            .path()
            .join("editor-build-plan/test-custom-acacia-editor/editor-package-build.json")
    );

    assert!(plan.artifacts.contains(&BundleArtifact::Cli));
    assert!(plan.artifacts.contains(&BundleArtifact::ManagedEngine));
    assert!(plan.artifacts.contains(&BundleArtifact::ManagedEditor));
    assert!(plan.artifacts.contains(&BundleArtifact::EditorApp));
    assert!(plan.artifacts.contains(&BundleArtifact::Launcher));
    assert!(plan.cargo_features.iter().any(|i| i == "editor-package-acacia-editor"));
    // The editor shell draws through Acacia UI, never a content renderer.
    assert!(plan.cargo_features.iter().any(|i| i == "editor-package-acacia-ui"));
    assert!(
        !plan
            .cargo_features
            .iter()
            .any(|i| i == "editor-package-acacia-rendering2d")
    );
    assert!(
        !plan
            .cargo_features
            .iter()
            .any(|i| i == "editor-package-acacia-rendering3d")
    );
    assert_eq!(
        plan.import_features,
        vec![
            "acacia-core",
            "acacia-input",
            "acacia-rendering",
            "acacia-ui",
            "acacia-window",
            "scripting-rs",
        ]
    );

    let manifest_text = std::fs::read_to_string(&plan.manifest_path).unwrap();
    let manifest = serde_json::from_str::<acacia_engine_packages::EditorPackageBuildManifest>(&manifest_text).unwrap();
    assert_eq!(manifest.mode, "custom");
    assert!(manifest.requested.iter().any(|i| i == "acacia-editor"));
    assert!(manifest.enabled.iter().any(|i| i == "acacia-editor"));
    assert!(manifest.enabled.iter().any(|i| i == "acacia-ui"));
    assert!(manifest.enabled.iter().any(|i| i == "acacia-script-rs"));
    assert!(!manifest.enabled.iter().any(|i| i == "acacia-rendering3d"));
}

#[test]
fn cli_only_artifacts_support_building_and_running_project_tests() {
    let cli_features = vec!["build".to_string(), "test".to_string()];
    assert_eq!(
        bundle_cargo_args(false, &[BundleArtifact::Cli], &cli_features),
        vec![
            "build",
            "-p",
            "acacia-cli",
            "--no-default-features",
            "--features",
            "acacia-cli/build,acacia-cli/test"
        ]
    );
}

#[test]
fn headed_artifacts_build_tools_before_authored_applications() {
    let cli_features = vec![
        "build".to_string(),
        "run".to_string(),
        "test".to_string(),
        "import".to_string(),
        "editor".to_string(),
    ];
    assert_eq!(
        bundle_cargo_args(
            true,
            &[
                BundleArtifact::Cli,
                BundleArtifact::ManagedEngine,
                BundleArtifact::ManagedEditor,
                BundleArtifact::EditorApp,
                BundleArtifact::Launcher,
            ],
            &cli_features,
        ),
        vec![
            "build",
            "-p",
            "acacia-cli",
            "--no-default-features",
            "--release",
            "--features",
            "acacia-cli/build,acacia-cli/run,acacia-cli/test,acacia-cli/import,acacia-cli/editor",
        ]
    );
}

#[test]
fn bundle_plans_scope_every_binary_across_all_bundled_profiles() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let output = tempfile::tempdir().unwrap();
    for (selector, must_have_cli, must_omit_cli, must_have_play_child, must_omit_play_child) in [
        (
            "core",
            vec!["build", "run", "test", "import", "acacia-core"],
            vec!["editor", "lighting", "acacia-rendering2d", "acacia-rendering3d"],
            vec!["play-backend", "gamepad", "input-maps", "node-references"],
            vec!["editor-package-acacia-editor", "editor-package-acacia-rendering2d"],
        ),
        (
            "editor-core",
            vec!["build", "run", "test", "import", "editor", "acacia-ui"],
            vec!["lighting", "acacia-rendering2d", "acacia-rendering3d"],
            vec![
                "play-backend",
                "gamepad",
                "input-maps",
                "node-references",
                "editor-package-acacia-editor",
                "editor-package-acacia-ui",
            ],
            vec!["editor-package-acacia-rendering2d", "editor-package-acacia-rendering3d"],
        ),
        (
            "headless",
            vec!["build", "run", "test", "import", "lighting", "acacia-rendering3d"],
            vec!["editor"],
            vec!["play-backend", "gamepad", "input-maps", "node-references"],
            vec!["editor-package-acacia-editor"],
        ),
        (
            "2d",
            vec!["editor", "acacia-rendering2d", "acacia-tilemap", "acacia-physics2d"],
            vec![
                "lighting",
                "acacia-rendering3d",
                "acacia-tilemap3d",
                "acacia-physics3d",
                "acacia-import-gltf",
            ],
            vec![
                "play-backend",
                "gamepad",
                "input-maps",
                "node-references",
                "editor-package-acacia-rendering2d",
                "editor-package-acacia-tilemap",
            ],
            vec![
                "editor-package-acacia-rendering3d",
                "editor-package-acacia-tilemap3d",
                "editor-package-acacia-physics3d",
            ],
        ),
        (
            "3d",
            vec![
                "editor",
                "lighting",
                "acacia-rendering3d",
                "acacia-tilemap3d",
                "acacia-import-gltf",
            ],
            vec!["acacia-rendering2d", "acacia-tilemap", "acacia-physics2d"],
            vec![
                "play-backend",
                "gamepad",
                "input-maps",
                "node-references",
                "editor-package-acacia-rendering3d",
                "editor-package-acacia-tilemap3d",
            ],
            vec![
                "editor-package-acacia-rendering2d",
                "editor-package-acacia-tilemap",
                "editor-package-acacia-physics2d",
            ],
        ),
        (
            "full",
            vec![
                "editor",
                "lighting",
                "acacia-rendering2d",
                "acacia-rendering3d",
                "acacia-ui",
            ],
            vec![],
            vec![
                "play-backend",
                "gamepad",
                "input-maps",
                "node-references",
                "editor-package-acacia-rendering2d",
                "editor-package-acacia-rendering3d",
            ],
            vec![],
        ),
    ] {
        let plan = prepare_bundle_plan(&root, output.path(), &format!("test-{selector}"), selector).unwrap();
        for feature in must_have_cli {
            assert!(
                plan.cli_features.iter().any(|f| f == feature),
                "{selector}: expected cli_features to include {feature}, got {:?}",
                plan.cli_features
            );
        }
        for feature in must_omit_cli {
            assert!(
                !plan.cli_features.iter().any(|f| f == feature),
                "{selector}: cli_features must omit {feature}, got {:?}",
                plan.cli_features
            );
        }
        for feature in must_have_play_child {
            assert!(
                plan.play_child_features.iter().any(|f| f == feature),
                "{selector}: expected play_child_features to include {feature}, got {:?}",
                plan.play_child_features
            );
        }
        for feature in must_omit_play_child {
            assert!(
                !plan.play_child_features.iter().any(|f| f == feature),
                "{selector}: play_child_features must omit {feature}, got {:?}",
                plan.play_child_features
            );
        }
    }
}

/// The staged macOS `.app` must use the launcher binary itself as its
/// `CFBundleExecutable` (`Contents/MacOS/acacia-launcher-app`), never a
/// generated bash wrapper: a script main executable cannot carry a
/// hardened-runtime signature and the old wrapper's hardcoded
/// `cd "{dev root}"` pinned the app to the build machine. The editor shell is staged only as the nested
/// editor helper app's executable, giving it a distinct macOS identity.
#[cfg(unix)]
#[test]
fn macos_bundle_entry_is_the_launcher_binary_not_a_wrapper_script() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let bin_dir = root.join("target/release");
    std::fs::create_dir_all(&bin_dir).unwrap();
    let launcher_bin = bin_dir.join("acacia-launcher-app");
    let editor_bin = bin_dir.join("acacia-editor-app");
    let play_child_bin = bin_dir.join("acacia-play-child");
    let cli_bin = bin_dir.join("acacia");
    let import_worker_bin = bin_dir.join("acacia-import-worker");
    std::fs::write(&launcher_bin, b"LAUNCHER-MACHO").unwrap();
    std::fs::write(&editor_bin, b"EDITOR-SHELL").unwrap();
    std::fs::write(&play_child_bin, b"PLAY-CHILD").unwrap();
    std::fs::write(&cli_bin, b"CLI").unwrap();
    std::fs::write(&import_worker_bin, b"IMPORT-WORKER").unwrap();
    let identity = engine_checkout(root);
    let manifest_path = root.join("editor-package-build.json");
    std::fs::write(&manifest_path, b"{}").unwrap();
    let app_dir = macos_app_dir(&root.join("target"));
    let stale_macos_dir = app_dir.join("Contents/MacOS");
    std::fs::create_dir_all(&stale_macos_dir).unwrap();
    std::fs::write(stale_macos_dir.join("stale-executable"), b"STALE").unwrap();

    stage_macos_acacia_bundle(
        &app_dir,
        AcaciaBundleStage {
            identity: &identity,
            root,
            launcher_bin: &launcher_bin,
            editor_bin: &editor_bin,
            editor_payload: &crate::dev_bundle::project::fixture_payload(root),
            launcher_payload: &crate::dev_bundle::project::fixture_payload(root),
            play_child_bin: &play_child_bin,
            cli_bin: &cli_bin,
            import_worker_bin: &import_worker_bin,
            managed: ManagedBuild {
                config: "Debug",
                defines: "",
            },
            test_runtime: Path::new("libacacia_runtime.so"),
            manifest_path: &manifest_path,
            artifacts: &[],
        },
    )
    .unwrap();

    let macos_dir = app_dir.join("Contents/MacOS");
    let entry = macos_dir.join("acacia-launcher-app");

    // Both applications own their installed executables and packed assets.
    let entry_meta = std::fs::symlink_metadata(&entry).unwrap();
    assert!(
        entry_meta.file_type().is_file(),
        "the app entry must be staged as the launcher binary, not written as a script"
    );
    let entry_bytes = std::fs::read(&entry).unwrap();
    assert_eq!(entry_bytes, b"LAUNCHER-MACHO");
    assert!(
        !entry_bytes.starts_with(b"#!"),
        "the app entry must not be a shell script"
    );

    // The CLI and the import worker are the entry's only siblings, named as
    // in every other install; a stale file from an earlier staging is gone.
    let mut staged: Vec<_> = std::fs::read_dir(&macos_dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    staged.sort();
    assert_eq!(staged, ["acacia", "acacia-import-worker", "acacia-launcher-app"]);
    assert!(
        !macos_dir.join("acacia-editor-app").exists(),
        "the editor shell must not remain a bare child of the launcher bundle"
    );
    assert_eq!(
        std::fs::read(macos_editor_helper_executable_path(&app_dir)).unwrap(),
        b"EDITOR-SHELL"
    );
    assert_eq!(std::fs::read_link(macos_dir.join("acacia")).unwrap(), cli_bin);
    assert_eq!(
        std::fs::read_link(macos_dir.join("acacia-import-worker")).unwrap(),
        import_worker_bin
    );

    // The manifest and samples land under Contents/Resources, where the
    // launcher and editor resolve them relative to current_exe.
    assert!(app_dir.join("Contents/Resources/editor-package-build.json").is_file());
    assert!(app_dir.join("Contents/Resources/engine/samples").is_dir());

    // CFBundleExecutable must name that entry.
    let plist = std::fs::read_to_string(app_dir.join("Contents/Info.plist")).unwrap();
    assert!(plist.contains("\t<key>CFBundleExecutable</key>\n\t<string>acacia-launcher-app</string>"));
}

/// The Linux `bin/` layout stages the real CLI (`acacia`), the launcher
/// (`acacia-launcher-app`), and the editor shell (`acacia-editor-app`) as
/// siblings, but never the removed `acacia-editor` dispatcher binary.
#[cfg(unix)]
#[test]
fn linux_bundle_stages_no_editor_dispatcher_binary() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let bin_dir = root.join("target/release");
    std::fs::create_dir_all(&bin_dir).unwrap();
    let launcher_bin = bin_dir.join("acacia-launcher-app");
    let editor_bin = bin_dir.join("acacia-editor-app");
    let play_child_bin = bin_dir.join("acacia-play-child");
    let cli_bin = bin_dir.join("acacia");
    let import_worker_bin = bin_dir.join("acacia-import-worker");
    std::fs::write(&launcher_bin, b"LAUNCHER").unwrap();
    std::fs::write(&editor_bin, b"EDITOR-SHELL").unwrap();
    std::fs::write(&play_child_bin, b"PLAY-CHILD").unwrap();
    std::fs::write(&cli_bin, b"CLI").unwrap();
    std::fs::write(&import_worker_bin, b"IMPORT-WORKER").unwrap();
    let identity = engine_checkout(root);
    let manifest_path = root.join("editor-package-build.json");
    std::fs::write(&manifest_path, b"{}").unwrap();
    let bundle_dir = root.join("target/dev-bundle/acacia-fedora");
    let stale_bin = bundle_dir.join("bin");
    std::fs::create_dir_all(&stale_bin).unwrap();
    std::fs::write(stale_bin.join("acacia-editor"), b"OLD-DISPATCHER").unwrap();

    stage_linux_acacia_bundle(
        &bundle_dir,
        AcaciaBundleStage {
            identity: &identity,
            root,
            launcher_bin: &launcher_bin,
            editor_bin: &editor_bin,
            editor_payload: &crate::dev_bundle::project::fixture_payload(root),
            launcher_payload: &crate::dev_bundle::project::fixture_payload(root),
            play_child_bin: &play_child_bin,
            cli_bin: &cli_bin,
            import_worker_bin: &import_worker_bin,
            managed: ManagedBuild {
                config: "Debug",
                defines: "",
            },
            test_runtime: Path::new("libacacia_runtime.so"),
            manifest_path: &manifest_path,
            artifacts: &[],
        },
    )
    .unwrap();

    let staged_bin = bundle_dir.join("bin");
    assert_eq!(std::fs::read(staged_bin.join("acacia")).unwrap(), b"CLI");
    assert_eq!(
        std::fs::read(staged_bin.join("acacia-launcher-app")).unwrap(),
        b"LAUNCHER"
    );
    assert_eq!(
        std::fs::read(staged_bin.join("acacia-editor-app")).unwrap(),
        b"EDITOR-SHELL"
    );
    assert_eq!(
        std::fs::read(staged_bin.join("acacia-play-child")).unwrap(),
        b"PLAY-CHILD"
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
/// `stage_cli_bundle` path rather than a headed app. The named `full`
/// profile keeps its editor and launcher artifacts. Both flavors stage the
/// CLI: staging the full CLI toolchain is a core-package invariant every
/// bundle flavor upholds.
#[test]
fn headless_and_full_engine_profiles_both_stage_the_cli() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let output = tempfile::tempdir().unwrap();

    let headless = prepare_bundle_plan(&root, output.path(), "test-cli-headless", "headless").unwrap();
    assert!(
        headless.artifacts.contains(&BundleArtifact::Cli),
        "the headless bundle must stage the CLI"
    );
    assert!(
        !requires_headed_app(&headless.artifacts),
        "the headless profile must not produce a headed app"
    );
    assert!(!headless.artifacts.contains(&BundleArtifact::EditorApp));
    assert!(!headless.artifacts.contains(&BundleArtifact::Launcher));
    assert!(!headless.artifacts.contains(&BundleArtifact::ManagedEditor));

    let full = prepare_bundle_plan(&root, output.path(), "test-cli-full", "full").unwrap();
    assert!(
        full.artifacts.contains(&BundleArtifact::Cli),
        "the full bundle must also stage the CLI"
    );
    assert!(requires_headed_app(&full.artifacts));
    assert!(full.artifacts.contains(&BundleArtifact::EditorApp));
    assert!(full.artifacts.contains(&BundleArtifact::Launcher));
}

#[test]
fn only_headed_apps_need_the_headed_feature() {
    let root = acacia_dev_support::workspace_root().unwrap();
    require_headed_app_packages(&root, false, false).unwrap();
    let headed = require_headed_app_packages(&root, false, true);
    if cfg!(feature = "headed") {
        headed.unwrap();
    } else {
        let error = headed.unwrap_err();
        assert!(
            matches!(
                error,
                BundleError::MissingHeadedAppFeatures {
                    ref app,
                    ref package,
                    ref features,
                } if HEADED_APPS.contains(&app.as_str()) && !package.is_empty() && !features.is_empty()
            ),
            "{error}"
        );
        if let BundleError::MissingHeadedAppFeatures { package, features, .. } = &error {
            let message = error.to_string();
            assert!(message.contains(package), "{message}");
            for feature in features {
                assert!(message.contains(feature), "{message}");
            }
            assert!(message.contains("--features headed"), "{message}");
            assert!(message.contains("just bundle"), "{message}");
        }
    }
}

#[test]
fn preflight_headed_applications_matches_compiled_features() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let result = project::preflight_headed_applications(&root, false);
    if cfg!(feature = "headed") {
        result.unwrap();
    } else {
        let error = result.unwrap_err();
        assert!(
            matches!(
                error,
                BundleError::MissingHeadedAppFeatures {
                    ref app,
                    ref package,
                    ref features,
                } if HEADED_APPS.contains(&app.as_str()) && !package.is_empty() && !features.is_empty()
            ),
            "{error}"
        );
        let message = error.to_string();
        assert!(message.contains("--features headed"), "{message}");
        assert!(message.contains("just bundle"), "{message}");
    }
}

/// CLI-staging invariant, staging layer (full profile, macOS): the headed
/// `.app` always stages the full CLI as `Contents/MacOS/acacia`, the
/// sibling binary the editor's File>Build resolves relative to its entry.
#[cfg(unix)]
#[test]
fn full_profile_macos_bundle_always_stages_the_full_cli() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let bin_dir = root.join("target/release");
    std::fs::create_dir_all(&bin_dir).unwrap();
    let launcher_bin = bin_dir.join("acacia-launcher-app");
    let editor_bin = bin_dir.join("acacia-editor-app");
    let play_child_bin = bin_dir.join("acacia-play-child");
    let cli_bin = bin_dir.join("acacia");
    let import_worker_bin = bin_dir.join("acacia-import-worker");
    std::fs::write(&launcher_bin, b"LAUNCHER").unwrap();
    std::fs::write(&editor_bin, b"EDITOR-SHELL").unwrap();
    std::fs::write(&play_child_bin, b"PLAY-CHILD").unwrap();
    std::fs::write(&cli_bin, b"CLI").unwrap();
    std::fs::write(&import_worker_bin, b"IMPORT-WORKER").unwrap();
    let identity = engine_checkout(root);
    let manifest_path = root.join("editor-package-build.json");
    std::fs::write(&manifest_path, b"{}").unwrap();
    let app_dir = macos_app_dir(&root.join("target"));

    stage_macos_acacia_bundle(
        &app_dir,
        AcaciaBundleStage {
            identity: &identity,
            root,
            launcher_bin: &launcher_bin,
            editor_bin: &editor_bin,
            editor_payload: &crate::dev_bundle::project::fixture_payload(root),
            launcher_payload: &crate::dev_bundle::project::fixture_payload(root),
            play_child_bin: &play_child_bin,
            cli_bin: &cli_bin,
            import_worker_bin: &import_worker_bin,
            managed: ManagedBuild {
                config: "Debug",
                defines: "",
            },
            test_runtime: Path::new("libacacia_runtime.so"),
            manifest_path: &manifest_path,
            artifacts: &[],
        },
    )
    .unwrap();

    let cli_entry = app_dir.join("Contents/MacOS/acacia");
    assert!(
        std::fs::symlink_metadata(&cli_entry).unwrap().file_type().is_symlink(),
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
    let launcher_bin = bin_dir.join("acacia-launcher-app");
    let editor_bin = bin_dir.join("acacia-editor-app");
    let play_child_bin = bin_dir.join("acacia-play-child");
    let cli_bin = bin_dir.join("acacia");
    let import_worker_bin = bin_dir.join("acacia-import-worker");
    std::fs::write(&launcher_bin, b"LAUNCHER").unwrap();
    std::fs::write(&editor_bin, b"EDITOR-SHELL").unwrap();
    std::fs::write(&play_child_bin, b"PLAY-CHILD").unwrap();
    std::fs::write(&cli_bin, b"CLI").unwrap();
    std::fs::write(&import_worker_bin, b"IMPORT-WORKER").unwrap();
    let identity = engine_checkout(root);
    let manifest_path = root.join("editor-package-build.json");
    std::fs::write(&manifest_path, b"{}").unwrap();
    let bundle_dir = root.join("target/dev-bundle/acacia-fedora");

    stage_linux_acacia_bundle(
        &bundle_dir,
        AcaciaBundleStage {
            identity: &identity,
            root,
            launcher_bin: &launcher_bin,
            editor_bin: &editor_bin,
            editor_payload: &crate::dev_bundle::project::fixture_payload(root),
            launcher_payload: &crate::dev_bundle::project::fixture_payload(root),
            play_child_bin: &play_child_bin,
            cli_bin: &cli_bin,
            import_worker_bin: &import_worker_bin,
            managed: ManagedBuild {
                config: "Debug",
                defines: "",
            },
            test_runtime: Path::new("libacacia_runtime.so"),
            manifest_path: &manifest_path,
            artifacts: &[],
        },
    )
    .unwrap();

    let cli_entry = bundle_dir.join("bin/acacia");
    assert!(
        std::fs::symlink_metadata(&cli_entry).unwrap().file_type().is_file(),
        "the full Linux bundle must stage the CLI as a file of its own"
    );
    assert_eq!(std::fs::read(&cli_entry).unwrap(), b"CLI");
}

#[test]
fn bundle_stage_lock_rejects_non_regular_lock_entries() {
    let temp = tempfile::tempdir().unwrap();
    let lock_path = temp.path().join(".acacia-dev-bundle.lock");
    std::fs::create_dir_all(&lock_path).unwrap();

    let error = BundleStageLock::acquire(temp.path()).unwrap_err();
    assert!(matches!(error, BundleError::InvalidStageLockFile { .. }), "{error}");
}

#[test]
fn requires_dotnet_checks_only_managed_artifacts() {
    assert!(!requires_dotnet(&[]));
    assert!(!requires_dotnet(&[BundleArtifact::Cli, BundleArtifact::EditorApp]));
    assert!(requires_dotnet(&[BundleArtifact::ManagedEngine]));
    assert!(requires_dotnet(&[BundleArtifact::ManagedEditor]));
}

#[test]
fn signs_headless_tools_only_for_macos() {
    assert!(signs_headless_tools(TargetPlatform::MacOS));
    for target in [TargetPlatform::Fedora, TargetPlatform::SteamOS, TargetPlatform::Ubuntu] {
        assert!(!signs_headless_tools(target));
    }
}

#[test]
fn cargo_packages_for_artifacts_maps_cli_and_editor_artifacts() {
    assert!(cargo_packages_for_artifacts(&[]).is_empty());
    assert!(
        cargo_packages_for_artifacts(&[
            BundleArtifact::ManagedEngine,
            BundleArtifact::ManagedEditor,
            BundleArtifact::Launcher,
        ])
        .is_empty()
    );
    assert_eq!(
        cargo_packages_for_artifacts(&[BundleArtifact::Cli]),
        vec!["acacia-cli", "acacia-import"]
    );
    assert_eq!(
        cargo_packages_for_artifacts(&[BundleArtifact::EditorApp]),
        vec!["acacia-play-child", "acacia-import"]
    );
    assert_eq!(
        cargo_packages_for_artifacts(&[BundleArtifact::EditorApp, BundleArtifact::Cli]),
        vec!["acacia-play-child", "acacia-cli", "acacia-import"]
    );
}

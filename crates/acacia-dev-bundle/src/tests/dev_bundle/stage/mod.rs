#[cfg(unix)]
use acacia_paths::install::{INSTALL_IDENTITY_FILE, InstallLayout};

use super::*;
use crate::dev_bundle::stage::checkout::engine_checkout;

#[cfg(unix)]
fn assert_plist_string(plist: &str, key: &str, value: &str) {
    let entry = format!("\t<key>{key}</key>\n\t<string>{value}</string>");
    assert!(plist.contains(&entry), "plist must map {key} to {value}");
}

#[cfg(unix)]
#[test]
fn macos_bundle_stages_nested_editor_helper_app_with_distinct_identity() {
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
    let app_dir = super::super::macos_app_dir(&root.join("target"));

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

    assert_eq!(
        capture::read(&app_dir.join("Contents/Resources").join(ENGINE_IDENTITY_FILE)).unwrap(),
        identity
    );
    let helper_app = macos_editor_helper_app_path(&app_dir);
    assert_eq!(helper_app, app_dir.join("Contents/Library/Helpers/Acacia Editor.app"));
    let helper_executable = macos_editor_helper_executable_path(&app_dir);
    assert_eq!(helper_executable, helper_app.join("Contents/MacOS/acacia-editor-app"));
    assert_eq!(std::fs::read(&helper_executable).unwrap(), b"EDITOR-SHELL");
    assert_eq!(
        std::fs::read(helper_executable.with_file_name("acacia-play-child")).unwrap(),
        b"PLAY-CHILD"
    );
    assert_eq!(
        std::fs::read_to_string(helper_app.join("Contents/PkgInfo")).unwrap(),
        "APPL????\n"
    );

    let plist = std::fs::read_to_string(helper_app.join("Contents/Info.plist")).unwrap();
    assert_plist_string(&plist, "CFBundleIdentifier", "dev.acacia.editor");
    assert_plist_string(&plist, "CFBundleDisplayName", "Acacia");
    assert_plist_string(&plist, "CFBundleName", "Acacia");
    assert_plist_string(&plist, "CFBundleExecutable", "acacia-editor-app");
    assert_plist_string(&plist, "LSMinimumSystemVersion", MACOS_MIN_OS_VERSION);

    let outer_plist = std::fs::read_to_string(app_dir.join("Contents/Info.plist")).unwrap();
    assert_plist_string(&outer_plist, "LSMinimumSystemVersion", MACOS_MIN_OS_VERSION);
    assert!(outer_plist.contains("<key>CFBundleDocumentTypes</key>"));
    assert!(outer_plist.contains("<key>UTExportedTypeDeclarations</key>"));
    assert!(outer_plist.contains("<string>dev.acacia.project</string>"));
    assert!(outer_plist.contains("<string>acaprj</string>"));
    assert_eq!(MACOS_MIN_OS_VERSION, "13.0");
}

#[cfg(unix)]
#[test]
fn missing_play_child_preserves_the_previous_bundle() {
    for stage_bundle in [stage_macos_acacia_bundle, stage_linux_acacia_bundle] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let binary = root.join("binary");
        std::fs::write(&binary, b"EXECUTABLE").unwrap();
        let missing_child = root.join("acacia-play-child");
        let bundle = root.join("bundle");
        std::fs::create_dir(&bundle).unwrap();
        let previous = bundle.join("previous");
        std::fs::write(&previous, b"PREVIOUS").unwrap();
        let error = stage_bundle(
            &bundle,
            AcaciaBundleStage {
                identity: &acacia_engine_identity::compiled(),
                root,
                launcher_bin: &binary,
                editor_bin: &binary,
                editor_payload: &crate::dev_bundle::project::fixture_payload(root),
                launcher_payload: &crate::dev_bundle::project::fixture_payload(root),
                play_child_bin: &missing_child,
                cli_bin: &binary,
                import_worker_bin: &binary,
                managed: ManagedBuild {
                    config: "Debug",
                    defines: "",
                },
                test_runtime: Path::new("libacacia_runtime.so"),
                manifest_path: &root.join("manifest.json"),
                artifacts: &[],
            },
        )
        .unwrap_err();
        assert!(
            matches!(
                error,
                BundleError::MissingBinary {
                    kind: "play child",
                    ref path,
                } if *path == missing_child
            ),
            "{error}"
        );
        assert_eq!(std::fs::read(&previous).unwrap(), b"PREVIOUS");
    }
}

#[test]
fn authored_applications_keep_distinct_payloads_after_build_outputs_are_removed() {
    for (stage_bundle, executable, payload, launcher_executable, launcher_payload) in [
        (
            stage_macos_acacia_bundle as fn(&Path, AcaciaBundleStage<'_>) -> Result<(), BundleError>,
            "Contents/Library/Helpers/Acacia Editor.app/Contents/MacOS/acacia-editor-app".to_owned(),
            "Contents/Library/Helpers/Acacia Editor.app/Contents/Resources",
            "Contents/MacOS/acacia-launcher-app".to_owned(),
            "Contents/Resources",
        ),
        (
            stage_linux_acacia_bundle,
            format!("bin/acacia-editor-app{}", std::env::consts::EXE_SUFFIX),
            "share/acacia-editor-app",
            format!("bin/acacia-launcher-app{}", std::env::consts::EXE_SUFFIX),
            "share/acacia-launcher-app",
        ),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let editor_bin = root.join("editor");
        let tools = root.join("tool");
        std::fs::write(&editor_bin, b"AUTHORED-EDITOR").unwrap();
        std::fs::write(&tools, b"TOOL").unwrap();
        let identity = engine_checkout(root);
        let manifest = root.join("editor-package-build.json");
        std::fs::write(&manifest, b"{}").unwrap();
        let source = crate::dev_bundle::project::fixture_payload(root);
        let launcher_source = crate::dev_bundle::project::fixture_payload(&root.join("launcher"));
        std::fs::write(launcher_source.join("data/worlds/main.bin"), b"LAUNCHER-WORLD").unwrap();
        let bundle = root.join("bundle");
        let stage = AcaciaBundleStage {
            identity: &identity,
            root,
            launcher_bin: &tools,
            editor_bin: &editor_bin,
            editor_payload: &source,
            launcher_payload: &launcher_source,
            play_child_bin: &tools,
            cli_bin: &tools,
            import_worker_bin: &tools,
            managed: ManagedBuild {
                config: "Debug",
                defines: "",
            },
            test_runtime: Path::new("libacacia_runtime.so"),
            manifest_path: &manifest,
            artifacts: &[],
        };
        stage_bundle(&bundle, stage).unwrap();
        std::fs::remove_file(source.join("data/worlds/main.bin")).unwrap();
        assert!(matches!(
            stage_bundle(&bundle, stage),
            Err(BundleError::MissingApplicationAsset { path }) if path == source.join("data/worlds/main.bin")
        ));
        std::fs::remove_dir_all(&source).unwrap();
        std::fs::remove_dir_all(&launcher_source).unwrap();
        std::fs::remove_file(&editor_bin).unwrap();
        assert_eq!(std::fs::read(bundle.join(launcher_executable)).unwrap(), b"TOOL");
        assert_eq!(
            std::fs::read(bundle.join(launcher_payload).join("data/worlds/main.bin")).unwrap(),
            b"LAUNCHER-WORLD"
        );
        assert_eq!(std::fs::read(bundle.join(executable)).unwrap(), b"AUTHORED-EDITOR");
        for file in [
            "data/runtime.bin",
            "data/catalog.bin",
            "data/worlds/main.bin",
            "scripts/editor.bin",
        ] {
            assert_eq!(std::fs::read(bundle.join(payload).join(file)).unwrap(), file.as_bytes());
        }
    }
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
    let identity = engine_checkout(root);
    let bundle_dir = root.join("target/dev-bundle/acacia-fedora");
    let stale_bin = bundle_dir.join("bin");
    let stale_resources = bundle_dir.join("resources");
    std::fs::create_dir_all(&stale_bin).unwrap();
    std::fs::create_dir_all(&stale_resources).unwrap();
    for stale in ["acacia-launcher-app", "acacia-editor-app", "acacia-editor"] {
        std::fs::write(stale_bin.join(stale), b"STALE-HEADED-ARTIFACT").unwrap();
    }
    std::fs::write(stale_bin.join("editor-package-build.json"), b"STALE-MANIFEST").unwrap();
    std::fs::write(stale_resources.join("editor-package-build.json"), b"STALE-MANIFEST").unwrap();

    stage_cli_bundle(
        &bundle_dir,
        CliBundleStage {
            identity: &identity,
            root,
            cli_bin: &cli_bin,
            import_worker_bin: &import_worker_bin,
            managed: ManagedBuild {
                config: "Debug",
                defines: "",
            },
            test_runtime: Path::new("libacacia_runtime.so"),
            artifacts: &[BundleArtifact::Cli],
        },
    )
    .unwrap();

    let staged_bin = bundle_dir.join("bin");
    let cli_entry = staged_bin.join("acacia");
    assert!(
        std::fs::symlink_metadata(&cli_entry).unwrap().file_type().is_symlink(),
        "the headless bundle must stage the CLI"
    );
    assert_eq!(std::fs::read_link(&cli_entry).unwrap(), cli_bin);
    assert_eq!(std::fs::read(&cli_entry).unwrap(), b"CLI");
    assert_eq!(
        std::fs::read_link(staged_bin.join("acacia-import-worker")).unwrap(),
        import_worker_bin
    );

    for absent in ["acacia-launcher-app", "acacia-editor-app", "acacia-editor"] {
        assert!(
            !staged_bin.join(absent).exists(),
            "the headless bundle must not stage the `{absent}` artifact"
        );
    }
    assert!(!staged_bin.join("editor-package-build.json").exists());
    assert!(!bundle_dir.join("resources/editor-package-build.json").exists());
    assert!(
        !super::super::macos_app_dir(&root.join("target")).exists(),
        "the headless bundle must not produce a macOS .app"
    );
}

#[cfg(unix)]
#[test]
fn staged_bundles_are_found_again_from_every_tool() {
    assert_eq!(INSTALL_IDENTITY_FILE, ENGINE_IDENTITY_FILE);
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let tool = root.join("tool");
    std::fs::write(&tool, b"TOOL").unwrap();
    let identity = engine_checkout(root);
    let manifest = root.join("editor-package-build.json");
    std::fs::write(&manifest, b"{}").unwrap();
    let payload = crate::dev_bundle::project::fixture_payload(root);
    let stage = AcaciaBundleStage {
        identity: &identity,
        root,
        launcher_bin: &tool,
        editor_bin: &tool,
        editor_payload: &payload,
        launcher_payload: &payload,
        play_child_bin: &tool,
        cli_bin: &tool,
        import_worker_bin: &tool,
        managed: ManagedBuild {
            config: "Debug",
            defines: "",
        },
        test_runtime: Path::new("libacacia_runtime.so"),
        manifest_path: &manifest,
        artifacts: &[],
    };
    let app_dir = root.join("acacia.app");
    stage_macos_acacia_bundle(&app_dir, stage).unwrap();
    let tree = root.join("tree");
    stage_linux_acacia_bundle(&tree, stage).unwrap();
    let cli_tree = root.join("cli");
    stage_cli_bundle(
        &cli_tree,
        CliBundleStage {
            identity: &identity,
            root,
            cli_bin: &tool,
            import_worker_bin: &tool,
            managed: ManagedBuild {
                config: "Debug",
                defines: "",
            },
            test_runtime: Path::new("libacacia_runtime.so"),
            artifacts: &[BundleArtifact::Cli],
        },
    )
    .unwrap();

    for (bundle, tools) in [
        (Bundle::macos(app_dir.join("Contents")), &Tool::ALL[..]),
        (Bundle::prefix(tree), &Tool::ALL[..]),
        (Bundle::prefix(cli_tree), &[Tool::Cli, Tool::ImportWorker][..]),
    ] {
        for &tool in tools {
            let executable = bundle.tool(tool);
            assert_eq!(std::fs::read(&executable).unwrap(), b"TOOL", "{tool:?}");
            assert_eq!(
                InstallLayout::of_executable(&executable),
                Some(InstallLayout::Bundle(bundle.clone())),
                "{tool:?}"
            );
        }
    }

    // Linux names a running program by its resolved path.
    let tree = Bundle::prefix(root.join("tree").canonicalize().unwrap());
    let running_cli = tree.tool(Tool::Cli).canonicalize().unwrap();
    assert_eq!(
        InstallLayout::of_executable(&running_cli).map(|layout| layout.tool(Tool::Editor)),
        Some(tree.tool(Tool::Editor))
    );
}

fn stage_cli(root: &Path, identity: &acacia_engine_identity::EngineBuildIdentity) -> Result<PathBuf, BundleError> {
    let tool = root.join("tool");
    std::fs::write(&tool, b"TOOL").unwrap();
    let bundle_dir = root.join("target/dev-bundle/acacia-fedora");
    stage_cli_bundle(
        &bundle_dir,
        CliBundleStage {
            identity,
            root,
            cli_bin: &tool,
            import_worker_bin: &tool,
            managed: ManagedBuild {
                config: "Debug",
                defines: "",
            },
            test_runtime: Path::new("libacacia_runtime.so"),
            artifacts: &[BundleArtifact::Cli],
        },
    )?;
    Ok(bundle_dir)
}

#[test]
fn the_engine_source_snapshot_is_stamped_with_the_captured_identity() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let identity = engine_checkout(root);
    let bundle_dir = stage_cli(root, &identity).unwrap();
    let engine = Bundle::prefix(bundle_dir).engine_source_dir();
    assert_eq!(capture::read(&engine.join(ENGINE_IDENTITY_FILE)).unwrap(), identity);
    assert_eq!(
        std::fs::read_to_string(engine.join("samples/sample-minimal/sample-minimal.acaprj")).unwrap(),
        "sample\n"
    );
    assert!(!engine.join("vendor").exists());
}

#[test]
fn a_source_that_is_not_the_captured_identity_fails_staging() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let identity = engine_checkout(root);
    let other = acacia_engine_identity::EngineBuildIdentity::new("0.1.0".into(), "2".repeat(40), false).unwrap();
    assert_ne!(identity, other);
    let error = stage_cli(root, &other).unwrap_err();
    assert!(
        matches!(error, BundleError::EngineIdentity(CaptureError::IdentityChanged { .. })),
        "{error}"
    );
}

#[test]
fn a_checkout_without_vendor_stages_the_engine_source() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let identity = engine_checkout(root);
    std::fs::remove_dir_all(root.join("vendor")).unwrap();
    let bundle_dir = stage_cli(root, &identity).unwrap();
    let engine = Bundle::prefix(bundle_dir).engine_source_dir();
    assert!(engine.join("Cargo.toml").is_file());
    assert!(!engine.join("vendor").exists());
}

#[test]
fn the_engine_source_snapshot_resolves_with_cargo_metadata_locked() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let identity = engine_checkout(root);
    let bundle_dir = stage_cli(root, &identity).unwrap();
    let engine = Bundle::prefix(bundle_dir).engine_source_dir();

    let output = std::process::Command::new("cargo")
        .current_dir(&engine)
        .args([
            "metadata",
            "--locked",
            "--offline",
            "--no-deps",
            "--format-version",
            "1",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        std::path::Path::new(metadata["workspace_root"].as_str().unwrap()),
        engine.canonicalize().unwrap()
    );
    assert_eq!(metadata["packages"][0]["name"], "acacia-engine-identity");

    let tracked = std::process::Command::new("git")
        .current_dir(root)
        .args(["ls-files", "-z"])
        .output()
        .unwrap();
    let mut expected: Vec<String> = tracked
        .stdout
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| String::from_utf8(path.to_vec()).unwrap())
        .collect();
    expected.push(ENGINE_IDENTITY_FILE.into());
    expected.sort();
    let staged: Vec<String> = acacia_project::native_plugins::engine_snapshot::inventory(&engine)
        .unwrap()
        .into_keys()
        .map(|path| path.to_str().unwrap().to_owned())
        .collect();
    assert_eq!(staged, expected);
}

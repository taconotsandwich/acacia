use super::*;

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
    std::fs::create_dir_all(root.join("samples")).unwrap();
    let manifest_path = root.join("editor-package-build.json");
    std::fs::write(&manifest_path, b"{}").unwrap();
    let app_dir = root.join("target/dev-app/acacia.app");

    stage_macos_acacia_bundle(
        &app_dir,
        AcaciaBundleStage {
            identity: &acacia_engine_identity::compiled(),
            root,
            launcher_bin: &launcher_bin,
            editor_bin: &editor_bin,
            play_child_bin: &play_child_bin,
            cli_bin: &cli_bin,
            import_worker_bin: &import_worker_bin,
            dotnet_config: "Debug",
            manifest_path: &manifest_path,
            artifacts: &[],
        },
    )
    .unwrap();

    assert_eq!(
        capture::read(
            &app_dir
                .join("Contents/Resources")
                .join(ENGINE_IDENTITY_FILE)
        )
        .unwrap(),
        acacia_engine_identity::compiled()
    );
    let helper_app = macos_editor_helper_app_path(&app_dir);
    assert_eq!(
        helper_app,
        app_dir.join("Contents/Library/Helpers/Acacia Editor.app")
    );
    let helper_executable = macos_editor_helper_executable_path(&app_dir);
    assert_eq!(
        helper_executable,
        helper_app.join("Contents/MacOS/acacia-editor-app")
    );
    assert_eq!(std::fs::read_link(&helper_executable).unwrap(), editor_bin);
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
    assert_plist_string(&plist, "CFBundleName", "Acacia Editor");
    assert_plist_string(&plist, "CFBundleExecutable", "acacia-editor-app");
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
                play_child_bin: &missing_child,
                cli_bin: &binary,
                import_worker_bin: &binary,
                dotnet_config: "Debug",
                manifest_path: &root.join("manifest.json"),
                artifacts: &[],
            },
        )
        .unwrap_err();
        assert!(error.contains("missing play child binary"), "{error}");
        assert_eq!(std::fs::read(&previous).unwrap(), b"PREVIOUS");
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
    std::fs::create_dir_all(root.join("samples")).unwrap();
    let bundle_dir = root.join("target/dev-bundle/acacia-fedora");
    let stale_bin = bundle_dir.join("bin");
    let stale_resources = bundle_dir.join("resources");
    std::fs::create_dir_all(&stale_bin).unwrap();
    std::fs::create_dir_all(&stale_resources).unwrap();
    for stale in ["acacia-launcher-app", "acacia-editor-app", "acacia-editor"] {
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
        &acacia_engine_identity::compiled(),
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

    for absent in ["acacia-launcher-app", "acacia-editor-app", "acacia-editor"] {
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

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

    let helper_app = macos_editor_helper_app_path(&app_dir);
    assert_eq!(
        helper_app,
        app_dir.join("Contents/Library/Helpers/Acacia Editor.app")
    );
    let helper_executable = macos_editor_helper_executable_path(&app_dir);
    assert_eq!(
        helper_executable,
        helper_app.join("Contents/MacOS/acacia-editor-shell")
    );
    assert_eq!(std::fs::read_link(&helper_executable).unwrap(), editor_bin);
    assert_eq!(
        std::fs::read_to_string(helper_app.join("Contents/PkgInfo")).unwrap(),
        "APPL????\n"
    );

    let plist = std::fs::read_to_string(helper_app.join("Contents/Info.plist")).unwrap();
    assert_plist_string(&plist, "CFBundleIdentifier", "dev.acacia.editor");
    assert_plist_string(&plist, "CFBundleName", "Acacia Editor");
    assert_plist_string(&plist, "CFBundleExecutable", "acacia-editor-shell");
}

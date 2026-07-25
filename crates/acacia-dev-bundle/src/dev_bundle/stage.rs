use std::path::Path;

use acacia_engine_packages::BundleArtifact;

use super::{
    cargo::binary_name,
    dotnet::copy_dotnet_bundle,
    file_ops::{copy_dir_contents, remove_dir_if_exists, symlink_file_replace, write_text_file},
};

fn stage_editor_package_manifest(resources_dir: &Path, manifest_path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(resources_dir)
        .map_err(|err| format!("create {}: {err}", resources_dir.display()))?;
    std::fs::copy(
        manifest_path,
        resources_dir.join("editor-package-build.json"),
    )
    .map_err(|err| format!("copy {}: {err}", manifest_path.display()))?;
    Ok(())
}

fn stage_sample_templates(root: &Path, resources_dir: &Path) -> Result<(), String> {
    let source = root.join("samples");
    let dest = resources_dir.join("samples");
    if !source.is_dir() {
        return Err(format!("missing samples directory: {}", source.display()));
    }
    remove_dir_if_exists(&dest)?;
    copy_dir_contents(&source, &dest)
}

#[derive(Clone, Copy)]
pub(super) struct AcaciaBundleStage<'a> {
    pub(super) root: &'a Path,
    pub(super) launcher_bin: &'a Path,
    pub(super) editor_bin: &'a Path,
    pub(super) cli_bin: &'a Path,
    pub(super) import_worker_bin: &'a Path,
    pub(super) dotnet_config: &'a str,
    pub(super) manifest_path: &'a Path,
    pub(super) artifacts: &'a [BundleArtifact],
}

pub(super) fn stage_macos_acacia_bundle(
    app_dir: &Path,
    stage: AcaciaBundleStage<'_>,
) -> Result<(), String> {
    let AcaciaBundleStage {
        root,
        launcher_bin,
        editor_bin,
        cli_bin,
        import_worker_bin,
        dotnet_config,
        manifest_path,
        artifacts,
    } = stage;
    if !launcher_bin.is_file() {
        return Err(format!(
            "missing launcher binary: {}",
            launcher_bin.display()
        ));
    }
    if !editor_bin.is_file() {
        return Err(format!("missing editor binary: {}", editor_bin.display()));
    }
    if !cli_bin.is_file() {
        return Err(format!("missing CLI binary: {}", cli_bin.display()));
    }
    if !import_worker_bin.is_file() {
        return Err(format!(
            "missing import worker binary: {}",
            import_worker_bin.display()
        ));
    }
    remove_dir_if_exists(app_dir)?;
    let macos_dir = app_dir.join("Contents/MacOS");
    let resources_dir = app_dir.join("Contents/Resources");
    std::fs::create_dir_all(&macos_dir)
        .map_err(|err| format!("create {}: {err}", macos_dir.display()))?;
    std::fs::create_dir_all(&resources_dir)
        .map_err(|err| format!("create {}: {err}", resources_dir.display()))?;
    // The bundle's CFBundleExecutable (`acacia`) is the launcher binary itself,
    // not a generated shell wrapper: a script main executable can never carry a
    // hardened-runtime signature or be notarized. Staging the real Mach-O as the
    // entry also drops the wrapper's hardcoded `cd "{dev root}"`, which pinned
    // the app to the machine that built it. Everything the launcher and the
    // editor it spawns need (the sibling `acacia-editor-shell`, the managed
    // `Contents/lib/dotnet`, `Contents/Resources/samples`, and the editor
    // package manifest) resolves relative to `std::env::current_exe()`, which on
    // an app-bundle run reports the in-`.app` entry path, so no working-directory
    // is assumed. `acacia-launcher` stays as a sibling alias for parity with the
    // Linux `bin/acacia-launcher` layout. `acacia-cli` is the bundled full CLI
    // the editor's File>Build resolves; the launcher is the sole front door, so
    // no `acacia-editor` dispatcher binary is staged.
    symlink_file_replace(launcher_bin, &macos_dir.join("acacia"))?;
    symlink_file_replace(launcher_bin, &macos_dir.join("acacia-launcher"))?;
    symlink_file_replace(editor_bin, &macos_dir.join("acacia-editor-shell"))?;
    symlink_file_replace(cli_bin, &macos_dir.join("acacia-cli"))?;
    symlink_file_replace(
        import_worker_bin,
        &macos_dir.join(binary_name("acacia-import-worker")),
    )?;
    copy_dotnet_bundle(
        root,
        &app_dir.join("Contents/lib/dotnet"),
        dotnet_config,
        artifacts,
    )?;
    stage_editor_package_manifest(&resources_dir, manifest_path)?;
    stage_sample_templates(root, &resources_dir)?;
    write_text_file(&app_dir.join("Contents/Info.plist"), &bundle_info_plist())?;
    write_text_file(&app_dir.join("Contents/PkgInfo"), "APPL????\n")
}

pub(super) fn stage_linux_acacia_bundle(
    bundle_dir: &Path,
    stage: AcaciaBundleStage<'_>,
) -> Result<(), String> {
    let AcaciaBundleStage {
        root,
        launcher_bin,
        editor_bin,
        cli_bin,
        import_worker_bin,
        dotnet_config,
        manifest_path,
        artifacts,
    } = stage;
    if !launcher_bin.is_file() {
        return Err(format!(
            "missing launcher binary: {}",
            launcher_bin.display()
        ));
    }
    if !editor_bin.is_file() {
        return Err(format!("missing editor binary: {}", editor_bin.display()));
    }
    if !cli_bin.is_file() {
        return Err(format!("missing CLI binary: {}", cli_bin.display()));
    }
    if !import_worker_bin.is_file() {
        return Err(format!(
            "missing import worker binary: {}",
            import_worker_bin.display()
        ));
    }
    remove_dir_if_exists(bundle_dir)?;
    let bin_dir = bundle_dir.join("bin");
    let resources_dir = bundle_dir.join("resources");
    std::fs::create_dir_all(&bin_dir)
        .map_err(|err| format!("create {}: {err}", bin_dir.display()))?;
    std::fs::create_dir_all(&resources_dir)
        .map_err(|err| format!("create {}: {err}", resources_dir.display()))?;
    // `bin/acacia` is the real CLI and `bin/acacia-launcher` the sole front
    // door; the editor shell is spawned by the launcher. No `acacia-editor`
    // dispatcher binary is staged.
    symlink_file_replace(launcher_bin, &bin_dir.join("acacia-launcher"))?;
    symlink_file_replace(editor_bin, &bin_dir.join("acacia-editor-shell"))?;
    symlink_file_replace(cli_bin, &bin_dir.join("acacia"))?;
    symlink_file_replace(
        import_worker_bin,
        &bin_dir.join(binary_name("acacia-import-worker")),
    )?;
    copy_dotnet_bundle(
        root,
        &bundle_dir.join("lib/dotnet"),
        dotnet_config,
        artifacts,
    )?;
    stage_editor_package_manifest(&bin_dir, manifest_path)?;
    stage_editor_package_manifest(&resources_dir, manifest_path)?;
    stage_sample_templates(root, &resources_dir)
}

pub(super) fn stage_cli_bundle(
    root: &Path,
    bundle_dir: &Path,
    cli_bin: &Path,
    import_worker_bin: &Path,
    dotnet_config: &str,
    artifacts: &[BundleArtifact],
) -> Result<(), String> {
    if !cli_bin.is_file() {
        return Err(format!("missing CLI binary: {}", cli_bin.display()));
    }
    if !import_worker_bin.is_file() {
        return Err(format!(
            "missing import worker binary: {}",
            import_worker_bin.display()
        ));
    }
    remove_dir_if_exists(bundle_dir)?;
    let bin_dir = bundle_dir.join("bin");
    let resources_dir = bundle_dir.join("resources");
    std::fs::create_dir_all(&bin_dir)
        .map_err(|err| format!("create {}: {err}", bin_dir.display()))?;
    std::fs::create_dir_all(&resources_dir)
        .map_err(|err| format!("create {}: {err}", resources_dir.display()))?;
    symlink_file_replace(cli_bin, &bin_dir.join(binary_name("acacia")))?;
    symlink_file_replace(
        import_worker_bin,
        &bin_dir.join(binary_name("acacia-import-worker")),
    )?;
    copy_dotnet_bundle(
        root,
        &bundle_dir.join("lib/dotnet"),
        dotnet_config,
        artifacts,
    )?;
    stage_sample_templates(root, &resources_dir)
}

/// The product marketing version, the single source of truth shared by the
/// bundle's `CFBundleShortVersionString` and the packaged artifact names
/// (`acacia-<version>-macos.dmg`, `acacia-<version>-<platform>.tar.gz`).
pub(super) const BUNDLE_SHORT_VERSION: &str = "0.1.0";
/// The build (technical) version, the bundle's `CFBundleVersion`.
const BUNDLE_V1: &str = "1";

fn bundle_info_plist() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDisplayName</key>
	<string>Acacia</string>
	<key>CFBundleExecutable</key>
	<string>acacia</string>
	<key>CFBundleIdentifier</key>
	<string>dev.acacia</string>
	<key>CFBundleName</key>
	<string>Acacia</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>{BUNDLE_SHORT_VERSION}</string>
	<key>CFBundleVersion</key>
	<string>{BUNDLE_V1}</string>
	<key>LSMinimumSystemVersion</key>
	<string>13.0</string>
	<key>NSDesktopFolderUsageDescription</key>
	<string>Acacia opens and manages local project folders.</string>
	<key>NSDocumentsFolderUsageDescription</key>
	<string>Acacia opens and manages local project folders.</string>
	<key>NSDownloadsFolderUsageDescription</key>
	<string>Acacia opens and manages local project folders.</string>
	<key>NSRemovableVolumesUsageDescription</key>
	<string>Acacia opens and manages local project folders.</string>
</dict>
</plist>
"#
    )
}

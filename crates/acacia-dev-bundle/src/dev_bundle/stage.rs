use std::path::Path;

use acacia_engine_packages::BundleArtifact;

use super::{
    cargo::binary_name,
    dotnet::copy_dotnet_bundle,
    file_ops::{
        copy_dir_contents, make_executable, remove_dir_if_exists, symlink_file_replace,
        write_text_file,
    },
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

pub(super) fn stage_macos_acacia_bundle(
    root: &Path,
    app_dir: &Path,
    launcher_bin: &Path,
    editor_bin: &Path,
    editor_cli_bin: &Path,
    cli_bin: &Path,
    dotnet_config: &str,
    manifest_path: &Path,
    artifacts: &[BundleArtifact],
) -> Result<(), String> {
    if !launcher_bin.is_file() {
        return Err(format!(
            "missing launcher binary: {}",
            launcher_bin.display()
        ));
    }
    if !editor_bin.is_file() {
        return Err(format!("missing editor binary: {}", editor_bin.display()));
    }
    if !editor_cli_bin.is_file() {
        return Err(format!(
            "missing editor CLI binary: {}",
            editor_cli_bin.display()
        ));
    }
    if !cli_bin.is_file() {
        return Err(format!("missing CLI binary: {}", cli_bin.display()));
    }
    let macos_dir = app_dir.join("Contents/MacOS");
    let resources_dir = app_dir.join("Contents/Resources");
    std::fs::create_dir_all(&macos_dir)
        .map_err(|err| format!("create {}: {err}", macos_dir.display()))?;
    std::fs::create_dir_all(&resources_dir)
        .map_err(|err| format!("create {}: {err}", resources_dir.display()))?;
    symlink_file_replace(launcher_bin, &macos_dir.join("acacia-launcher-bin"))?;
    symlink_file_replace(launcher_bin, &macos_dir.join("acacia-launcher"))?;
    symlink_file_replace(editor_bin, &macos_dir.join("acacia-editor-shell"))?;
    symlink_file_replace(editor_cli_bin, &macos_dir.join("acacia-editor"))?;
    symlink_file_replace(cli_bin, &macos_dir.join("acacia-cli"))?;
    copy_dotnet_bundle(
        root,
        &app_dir.join("Contents/lib/dotnet"),
        dotnet_config,
        artifacts,
    )?;
    stage_editor_package_manifest(&resources_dir, manifest_path)?;
    stage_sample_templates(root, &resources_dir)?;
    write_text_file(&app_dir.join("Contents/Info.plist"), BUNDLE_INFO_PLIST)?;
    write_text_file(&app_dir.join("Contents/PkgInfo"), "APPL????\n")?;
    let wrapper = format!(
        "#!/usr/bin/env bash\nset -euo pipefail\ncd \"{}\"\nexec \"$(dirname \"${{BASH_SOURCE[0]}}\")/acacia-launcher-bin\"\n",
        root.display()
    );
    let wrapper_path = macos_dir.join("acacia");
    write_text_file(&wrapper_path, &wrapper)?;
    make_executable(&wrapper_path)
}

pub(super) fn stage_linux_acacia_bundle(
    root: &Path,
    bundle_dir: &Path,
    launcher_bin: &Path,
    editor_bin: &Path,
    editor_cli_bin: &Path,
    cli_bin: &Path,
    dotnet_config: &str,
    manifest_path: &Path,
    artifacts: &[BundleArtifact],
) -> Result<(), String> {
    if !launcher_bin.is_file() {
        return Err(format!(
            "missing launcher binary: {}",
            launcher_bin.display()
        ));
    }
    if !editor_bin.is_file() {
        return Err(format!("missing editor binary: {}", editor_bin.display()));
    }
    if !editor_cli_bin.is_file() {
        return Err(format!(
            "missing editor CLI binary: {}",
            editor_cli_bin.display()
        ));
    }
    if !cli_bin.is_file() {
        return Err(format!("missing CLI binary: {}", cli_bin.display()));
    }
    let bin_dir = bundle_dir.join("bin");
    let resources_dir = bundle_dir.join("resources");
    std::fs::create_dir_all(&bin_dir)
        .map_err(|err| format!("create {}: {err}", bin_dir.display()))?;
    std::fs::create_dir_all(&resources_dir)
        .map_err(|err| format!("create {}: {err}", resources_dir.display()))?;
    symlink_file_replace(launcher_bin, &bin_dir.join("acacia-launcher"))?;
    symlink_file_replace(editor_bin, &bin_dir.join("acacia-editor-shell"))?;
    symlink_file_replace(editor_cli_bin, &bin_dir.join("acacia-editor"))?;
    symlink_file_replace(cli_bin, &bin_dir.join("acacia"))?;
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
    dotnet_config: &str,
    artifacts: &[BundleArtifact],
) -> Result<(), String> {
    if !cli_bin.is_file() {
        return Err(format!("missing CLI binary: {}", cli_bin.display()));
    }
    let bin_dir = bundle_dir.join("bin");
    let resources_dir = bundle_dir.join("resources");
    std::fs::create_dir_all(&bin_dir)
        .map_err(|err| format!("create {}: {err}", bin_dir.display()))?;
    std::fs::create_dir_all(&resources_dir)
        .map_err(|err| format!("create {}: {err}", resources_dir.display()))?;
    symlink_file_replace(cli_bin, &bin_dir.join(binary_name("acacia")))?;
    copy_dotnet_bundle(
        root,
        &bundle_dir.join("lib/dotnet"),
        dotnet_config,
        artifacts,
    )?;
    stage_sample_templates(root, &resources_dir)
}

const BUNDLE_INFO_PLIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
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
	<string>0.1.0</string>
	<key>CFBundleVersion</key>
	<string>1</string>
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
"#;

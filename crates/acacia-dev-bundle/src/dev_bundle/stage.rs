use std::path::{Path, PathBuf};

use acacia_engine_identity::{capture, EngineBuildIdentity, ENGINE_IDENTITY_FILE};
use acacia_engine_packages::BundleArtifact;

use super::{
    cargo::binary_name,
    dotnet::copy_dotnet_bundle,
    file_ops::{copy_dir_contents, remove_dir_if_exists, symlink_file_replace, write_text_file},
};

pub fn macos_editor_helper_app_path(app_dir: &Path) -> PathBuf {
    app_dir.join("Contents/Library/Helpers/Acacia Editor.app")
}

pub fn macos_editor_helper_executable_path(app_dir: &Path) -> PathBuf {
    macos_editor_helper_app_path(app_dir).join("Contents/MacOS/acacia-editor-app")
}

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
    pub(super) identity: &'a EngineBuildIdentity,
    pub(super) root: &'a Path,
    pub(super) launcher_bin: &'a Path,
    pub(super) launcher_payload: &'a Path,
    pub(super) editor_bin: &'a Path,
    pub(super) editor_payload: &'a Path,
    pub(super) play_child_bin: &'a Path,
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
        identity,
        root,
        launcher_bin,
        launcher_payload,
        editor_bin,
        editor_payload,
        play_child_bin,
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
    if !play_child_bin.is_file() {
        return Err(format!(
            "missing play child binary: {}",
            play_child_bin.display()
        ));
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
    super::project::validate_payload(editor_payload)?;
    super::project::validate_payload(launcher_payload)?;
    remove_dir_if_exists(app_dir)?;
    let macos_dir = app_dir.join("Contents/MacOS");
    let resources_dir = app_dir.join("Contents/Resources");
    let editor_helper_app = macos_editor_helper_app_path(app_dir);
    let editor_helper_macos_dir = editor_helper_app.join("Contents/MacOS");
    std::fs::create_dir_all(&macos_dir)
        .map_err(|err| format!("create {}: {err}", macos_dir.display()))?;
    std::fs::create_dir_all(&resources_dir)
        .map_err(|err| format!("create {}: {err}", resources_dir.display()))?;
    std::fs::create_dir_all(&editor_helper_macos_dir)
        .map_err(|err| format!("create {}: {err}", editor_helper_macos_dir.display()))?;
    // The bundle's CFBundleExecutable (`acacia`) is the launcher binary itself,
    // not a generated shell wrapper: a script main executable can never carry a
    // hardened-runtime signature or be notarized. Staging the real Mach-O as the
    // entry also drops the wrapper's hardcoded `cd "{dev root}"`, which pinned
    // the app to the machine that built it. Everything the launcher needs
    // resolves relative to `std::env::current_exe()`, which on an app-bundle run
    // reports the in-`.app` entry path, so no working-directory is assumed. The
    // editor shell is the main executable of its own nested helper app so macOS
    // assigns it a distinct application identity and Dock tile. Launcher lookup
    // and the editor's managed runtime, samples, and package manifest resolution
    // recognise that helper prefix and resolve from the outer app's `Contents`.
    // `acacia-launcher-app` stays as a sibling alias for parity with the Linux
    // `bin/acacia-launcher-app` layout. `acacia-cli` is the bundled full CLI; the
    // launcher is the sole front door, so no `acacia-editor` dispatcher binary
    // is staged.
    for name in ["acacia", "acacia-launcher-app"] {
        std::fs::copy(launcher_bin, macos_dir.join(name))
            .map_err(|error| format!("stage launcher executable: {error}"))?;
    }
    super::project::stage_payload(launcher_payload, &resources_dir)?;
    std::fs::copy(editor_bin, macos_editor_helper_executable_path(app_dir))
        .map_err(|error| format!("stage editor executable: {error}"))?;
    super::project::stage_payload(
        editor_payload,
        &editor_helper_app.join("Contents/Resources"),
    )?;
    symlink_file_replace(
        play_child_bin,
        &editor_helper_macos_dir.join(binary_name("acacia-play-child")),
    )?;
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
    capture::write(&resources_dir.join(ENGINE_IDENTITY_FILE), identity)?;
    stage_sample_templates(root, &resources_dir)?;
    write_text_file(
        &editor_helper_app.join("Contents/Info.plist"),
        &editor_bundle_info_plist(),
    )?;
    write_text_file(&editor_helper_app.join("Contents/PkgInfo"), "APPL????\n")?;
    write_text_file(&app_dir.join("Contents/Info.plist"), &bundle_info_plist())?;
    write_text_file(&app_dir.join("Contents/PkgInfo"), "APPL????\n")
}

pub(super) fn stage_linux_acacia_bundle(
    bundle_dir: &Path,
    stage: AcaciaBundleStage<'_>,
) -> Result<(), String> {
    let AcaciaBundleStage {
        identity,
        root,
        launcher_bin,
        launcher_payload,
        editor_bin,
        editor_payload,
        play_child_bin,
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
    if !play_child_bin.is_file() {
        return Err(format!(
            "missing play child binary: {}",
            play_child_bin.display()
        ));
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
    super::project::validate_payload(editor_payload)?;
    super::project::validate_payload(launcher_payload)?;
    remove_dir_if_exists(bundle_dir)?;
    let bin_dir = bundle_dir.join("bin");
    let resources_dir = bundle_dir.join("resources");
    std::fs::create_dir_all(&bin_dir)
        .map_err(|err| format!("create {}: {err}", bin_dir.display()))?;
    std::fs::create_dir_all(&resources_dir)
        .map_err(|err| format!("create {}: {err}", resources_dir.display()))?;
    // `bin/acacia` is the real CLI and `bin/acacia-launcher-app` the sole front
    // door; the editor shell is spawned by the launcher. No `acacia-editor`
    // dispatcher binary is staged.
    std::fs::copy(launcher_bin, bin_dir.join("acacia-launcher-app"))
        .map_err(|error| format!("stage launcher executable: {error}"))?;
    super::project::stage_payload(
        launcher_payload,
        &bundle_dir.join("share/acacia-launcher-app"),
    )?;
    std::fs::copy(editor_bin, bin_dir.join("acacia-editor-app"))
        .map_err(|error| format!("stage editor executable: {error}"))?;
    super::project::stage_payload(editor_payload, &bundle_dir.join("share/acacia-editor-app"))?;
    symlink_file_replace(
        play_child_bin,
        &bin_dir.join(binary_name("acacia-play-child")),
    )?;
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
    capture::write(&resources_dir.join(ENGINE_IDENTITY_FILE), identity)?;
    stage_sample_templates(root, &resources_dir)
}

pub(super) fn stage_cli_bundle(
    root: &Path,
    bundle_dir: &Path,
    cli_bin: &Path,
    import_worker_bin: &Path,
    dotnet_config: &str,
    artifacts: &[BundleArtifact],
    identity: &EngineBuildIdentity,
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
    stage_sample_templates(root, &resources_dir)?;
    capture::write(&resources_dir.join(ENGINE_IDENTITY_FILE), identity)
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

fn editor_bundle_info_plist() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDisplayName</key>
	<string>Acacia Editor</string>
	<key>CFBundleExecutable</key>
	<string>acacia-editor-app</string>
	<key>CFBundleIdentifier</key>
	<string>dev.acacia.editor</string>
	<key>CFBundleName</key>
	<string>Acacia Editor</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>{BUNDLE_SHORT_VERSION}</string>
	<key>CFBundleVersion</key>
	<string>{BUNDLE_V1}</string>
	<key>LSMinimumSystemVersion</key>
	<string>13.0</string>
	<key>NSCameraUsageDescription</key>
	<string>Acacia Editor uses the camera for project content.</string>
	<key>NSDesktopFolderUsageDescription</key>
	<string>Acacia Editor opens and manages local project folders.</string>
	<key>NSDocumentsFolderUsageDescription</key>
	<string>Acacia Editor opens and manages local project folders.</string>
	<key>NSDownloadsFolderUsageDescription</key>
	<string>Acacia Editor opens and manages local project folders.</string>
	<key>NSRemovableVolumesUsageDescription</key>
	<string>Acacia Editor opens and manages local project folders.</string>
</dict>
</plist>
"#
    )
}

#[cfg(test)]
#[path = "../tests/dev_bundle/stage/mod.rs"]
mod tests;

use std::path::{Path, PathBuf};

use acacia_engine_identity::{ENGINE_IDENTITY_FILE, EngineBuildIdentity, capture, capture::CaptureError};
use acacia_engine_packages::BundleArtifact;
use acacia_paths::install::{Bundle, MACOS_EDITOR_HELPER_APP, Tool};
use acacia_project::{native_plugins::engine_snapshot, platform::MACOS_MIN_OS_VERSION};

use super::{
    BundleError,
    dotnet::{ManagedBuild, copy_dotnet_bundle},
    file_ops::{ensure_parent, remove_dir_if_exists, symlink_file_replace, write_text_file},
};

fn macos_app_bundle(app_dir: &Path) -> Bundle {
    Bundle::macos(app_dir.join("Contents"))
}

pub fn macos_editor_helper_app_path(app_dir: &Path) -> PathBuf {
    app_dir.join("Contents").join(MACOS_EDITOR_HELPER_APP)
}

pub fn macos_editor_helper_executable_path(app_dir: &Path) -> PathBuf {
    macos_app_bundle(app_dir).tool(Tool::Editor)
}

/// Copy `source` to where `bundle` keeps `tool`.
fn stage_tool_copy(bundle: &Bundle, tool: Tool, source: &Path) -> Result<PathBuf, BundleError> {
    let dest = bundle.tool(tool);
    ensure_parent(&dest)?;
    std::fs::copy(source, &dest).map_err(|err| BundleError::IO {
        action: "stage",
        path: dest.clone(),
        source: err,
    })?;
    Ok(dest)
}

/// Link `source` into where `bundle` keeps `tool`.
fn stage_tool_link(bundle: &Bundle, tool: Tool, source: &Path) -> Result<(), BundleError> {
    let dest = bundle.tool(tool);
    ensure_parent(&dest)?;
    symlink_file_replace(source, &dest)
}

fn stage_editor_package_manifest(resources_dir: &Path, manifest_path: &Path) -> Result<(), BundleError> {
    std::fs::create_dir_all(resources_dir).map_err(|source| BundleError::IO {
        action: "create",
        path: resources_dir.to_path_buf(),
        source,
    })?;
    std::fs::copy(manifest_path, resources_dir.join("editor-package-build.json")).map_err(|source| {
        BundleError::IO {
            action: "copy",
            path: manifest_path.to_path_buf(),
            source,
        }
    })?;
    Ok(())
}

/// Copy the engine source at `root`, the samples among it, to where `bundle`
/// keeps its engine source snapshot, and stamp the snapshot with `identity`.
/// The source must still have the identity the build captured.
fn stage_engine_source(root: &Path, bundle: &Bundle, identity: &EngineBuildIdentity) -> Result<(), BundleError> {
    let engine = bundle.engine_source_dir();
    let retained = engine_snapshot::retain(root, &engine)?;
    if retained.identity != *identity {
        return Err(CaptureError::IdentityChanged {
            expected: identity.clone(),
            actual: retained.identity,
        }
        .into());
    }
    capture::write(&engine.join(ENGINE_IDENTITY_FILE), identity)?;
    Ok(())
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
    pub(super) managed: ManagedBuild<'a>,
    /// The engine library built for tests, shipped beside `Acacia.Testing`.
    pub(super) test_runtime: &'a Path,
    pub(super) manifest_path: &'a Path,
    pub(super) artifacts: &'a [BundleArtifact],
}

pub(super) fn stage_macos_acacia_bundle(app_dir: &Path, stage: AcaciaBundleStage<'_>) -> Result<(), BundleError> {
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
        managed,
        test_runtime,
        manifest_path,
        artifacts,
    } = stage;
    require_binary("launcher", launcher_bin)?;
    require_binary("editor", editor_bin)?;
    require_binary("play child", play_child_bin)?;
    require_binary("CLI", cli_bin)?;
    require_binary("import worker", import_worker_bin)?;
    super::project::validate_payload(editor_payload)?;
    super::project::validate_payload(launcher_payload)?;
    remove_dir_if_exists(app_dir)?;
    let bundle = macos_app_bundle(app_dir);
    let resources_dir = bundle.resources_dir();
    let editor_helper_app = macos_editor_helper_app_path(app_dir);
    std::fs::create_dir_all(&resources_dir).map_err(|source| BundleError::IO {
        action: "create",
        path: resources_dir.clone(),
        source,
    })?;
    // The bundle's CFBundleExecutable (`acacia-launcher-app`) is the launcher
    // binary itself, not a generated shell wrapper: a script main executable
    // can never carry a hardened-runtime signature or be notarized. Staging the
    // real Mach-O as the entry also drops the wrapper's hardcoded
    // `cd "{dev root}"`, which pinned the app to the machine that built it.
    // Everything the launcher needs resolves relative to
    // `std::env::current_exe()`, which on an app-bundle run reports the
    // in-`.app` entry path, so no working-directory is assumed. The editor shell
    // is the main executable of its own nested helper app so macOS assigns it a
    // distinct application identity and Dock tile. Launcher lookup and the
    // editor's managed runtime, samples, and package manifest resolution
    // recognise that helper prefix and resolve from the outer app's `Contents`.
    // Every tool keeps the name it has in the Linux `bin/` layout, so `acacia`
    // is the bundled full CLI; the launcher is the sole front door, so no
    // `acacia-editor` dispatcher binary is staged.
    stage_tool_copy(&bundle, Tool::Launcher, launcher_bin)?;
    super::project::stage_payload(launcher_payload, &resources_dir)?;
    stage_tool_copy(&bundle, Tool::Editor, editor_bin)?;
    super::project::stage_payload(editor_payload, &editor_helper_app.join("Contents/Resources"))?;
    stage_tool_link(&bundle, Tool::PlayChild, play_child_bin)?;
    stage_tool_link(&bundle, Tool::Cli, cli_bin)?;
    stage_tool_link(&bundle, Tool::ImportWorker, import_worker_bin)?;
    copy_dotnet_bundle(root, &bundle.dotnet_dir(), managed, artifacts, test_runtime)?;
    stage_editor_package_manifest(&resources_dir, manifest_path)?;
    capture::write(&resources_dir.join(ENGINE_IDENTITY_FILE), identity)?;
    stage_engine_source(root, &bundle, identity)?;
    write_text_file(
        &editor_helper_app.join("Contents/Info.plist"),
        &editor_bundle_info_plist(),
    )?;
    write_text_file(&editor_helper_app.join("Contents/PkgInfo"), "APPL????\n")?;
    write_text_file(&app_dir.join("Contents/Info.plist"), &bundle_info_plist())?;
    write_text_file(&app_dir.join("Contents/PkgInfo"), "APPL????\n")
}

pub(super) fn stage_linux_acacia_bundle(bundle_dir: &Path, stage: AcaciaBundleStage<'_>) -> Result<(), BundleError> {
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
        managed,
        test_runtime,
        manifest_path,
        artifacts,
    } = stage;
    require_binary("launcher", launcher_bin)?;
    require_binary("editor", editor_bin)?;
    require_binary("play child", play_child_bin)?;
    require_binary("CLI", cli_bin)?;
    require_binary("import worker", import_worker_bin)?;
    super::project::validate_payload(editor_payload)?;
    super::project::validate_payload(launcher_payload)?;
    remove_dir_if_exists(bundle_dir)?;
    let bundle = Bundle::prefix(bundle_dir.to_path_buf());
    let resources_dir = bundle.resources_dir();
    std::fs::create_dir_all(&resources_dir).map_err(|source| BundleError::IO {
        action: "create",
        path: resources_dir.clone(),
        source,
    })?;
    // `bin/acacia` is the real CLI and `bin/acacia-launcher-app` the sole front
    // door; the editor shell is spawned by the launcher. No `acacia-editor`
    // dispatcher binary is staged.
    stage_tool_copy(&bundle, Tool::Launcher, launcher_bin)?;
    super::project::stage_payload(launcher_payload, &bundle_dir.join("share/acacia-launcher-app"))?;
    stage_tool_copy(&bundle, Tool::Editor, editor_bin)?;
    super::project::stage_payload(editor_payload, &bundle_dir.join("share/acacia-editor-app"))?;
    stage_tool_link(&bundle, Tool::PlayChild, play_child_bin)?;
    // Linux names a running program by the file its link points at, and the CLI
    // starts the editor beside it, so it is a file of the bundle.
    stage_tool_copy(&bundle, Tool::Cli, cli_bin)?;
    stage_tool_link(&bundle, Tool::ImportWorker, import_worker_bin)?;
    copy_dotnet_bundle(root, &bundle.dotnet_dir(), managed, artifacts, test_runtime)?;
    stage_editor_package_manifest(&resources_dir, manifest_path)?;
    capture::write(&resources_dir.join(ENGINE_IDENTITY_FILE), identity)?;
    stage_engine_source(root, &bundle, identity)
}

/// What a headless bundle stages: the CLI and import worker, without the
/// launcher, editor or Play child of an [`AcaciaBundleStage`].
#[derive(Clone, Copy)]
pub(super) struct CliBundleStage<'a> {
    pub(super) identity: &'a EngineBuildIdentity,
    pub(super) root: &'a Path,
    pub(super) cli_bin: &'a Path,
    pub(super) import_worker_bin: &'a Path,
    pub(super) managed: ManagedBuild<'a>,
    /// The engine library built for tests, shipped beside `Acacia.Testing`.
    pub(super) test_runtime: &'a Path,
    pub(super) artifacts: &'a [BundleArtifact],
}

pub(super) fn stage_cli_bundle(bundle_dir: &Path, stage: CliBundleStage<'_>) -> Result<(), BundleError> {
    let CliBundleStage {
        identity,
        root,
        cli_bin,
        import_worker_bin,
        managed,
        test_runtime,
        artifacts,
    } = stage;
    require_binary("CLI", cli_bin)?;
    require_binary("import worker", import_worker_bin)?;
    remove_dir_if_exists(bundle_dir)?;
    let bundle = Bundle::prefix(bundle_dir.to_path_buf());
    let resources_dir = bundle.resources_dir();
    std::fs::create_dir_all(&resources_dir).map_err(|source| BundleError::IO {
        action: "create",
        path: resources_dir.clone(),
        source,
    })?;
    stage_tool_link(&bundle, Tool::Cli, cli_bin)?;
    stage_tool_link(&bundle, Tool::ImportWorker, import_worker_bin)?;
    copy_dotnet_bundle(root, &bundle.dotnet_dir(), managed, artifacts, test_runtime)?;
    stage_engine_source(root, &bundle, identity)?;
    capture::write(&resources_dir.join(ENGINE_IDENTITY_FILE), identity)?;
    Ok(())
}

fn require_binary(kind: &'static str, path: &Path) -> Result<(), BundleError> {
    if !path.is_file() {
        return Err(BundleError::MissingBinary {
            kind,
            path: path.to_path_buf(),
        });
    }
    Ok(())
}

/// The product marketing version, the single source of truth shared by the
/// bundle's `CFBundleShortVersionString` and the packaged artifact names
/// (`acacia-<version>-macos.dmg`, `acacia-<version>-<platform>.tar.gz`).
pub(super) const BUNDLE_SHORT_VERSION: &str = "0.1.0";
/// The build (technical) version, the bundle's `CFBundleVersion`.
const BUNDLE_VERSION: &str = "0";

fn bundle_info_plist() -> String {
    let executable = Tool::Launcher.file_name();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDisplayName</key>
	<string>Acacia</string>
	<key>CFBundleDocumentTypes</key>
	<array>
		<dict>
			<key>CFBundleTypeName</key>
			<string>Acacia Project</string>
			<key>CFBundleTypeRole</key>
			<string>Editor</string>
			<key>LSHandlerRank</key>
			<string>Owner</string>
			<key>LSItemContentTypes</key>
			<array>
				<string>dev.acacia.project</string>
			</array>
		</dict>
	</array>
	<key>CFBundleExecutable</key>
	<string>{executable}</string>
	<key>CFBundleIdentifier</key>
	<string>dev.acacia</string>
	<key>CFBundleName</key>
	<string>Acacia</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>{BUNDLE_SHORT_VERSION}</string>
	<key>CFBundleVersion</key>
	<string>{BUNDLE_VERSION}</string>
	<key>LSMinimumSystemVersion</key>
	<string>{MACOS_MIN_OS_VERSION}</string>
	<key>NSDesktopFolderUsageDescription</key>
	<string>Acacia opens and manages local project folders.</string>
	<key>NSDocumentsFolderUsageDescription</key>
	<string>Acacia opens and manages local project folders.</string>
	<key>NSDownloadsFolderUsageDescription</key>
	<string>Acacia opens and manages local project folders.</string>
	<key>NSRemovableVolumesUsageDescription</key>
	<string>Acacia opens and manages local project folders.</string>
	<key>UTExportedTypeDeclarations</key>
	<array>
		<dict>
			<key>UTTypeConformsTo</key>
			<array>
				<string>public.plain-text</string>
				<string>public.utf8-plain-text</string>
			</array>
			<key>UTTypeDescription</key>
			<string>Acacia Project</string>
			<key>UTTypeIdentifier</key>
			<string>dev.acacia.project</string>
			<key>UTTypeTagSpecification</key>
			<dict>
				<key>public.filename-extension</key>
				<array>
					<string>acaprj</string>
				</array>
			</dict>
		</dict>
	</array>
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
	<string>Acacia</string>
	<key>CFBundleExecutable</key>
	<string>acacia-editor-app</string>
	<key>CFBundleIdentifier</key>
	<string>dev.acacia.editor</string>
	<key>CFBundleName</key>
	<string>Acacia</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>{BUNDLE_SHORT_VERSION}</string>
	<key>CFBundleVersion</key>
	<string>{BUNDLE_VERSION}</string>
	<key>LSMinimumSystemVersion</key>
	<string>{MACOS_MIN_OS_VERSION}</string>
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
#[path = "../tests/dev_bundle/stage/checkout.rs"]
pub(crate) mod checkout;

#[cfg(test)]
#[path = "../tests/dev_bundle/stage/mod.rs"]
mod tests;

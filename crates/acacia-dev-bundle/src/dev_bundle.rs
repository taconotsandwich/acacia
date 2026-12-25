use std::{
    fs::{self, OpenOptions},
    io::ErrorKind,
    path::{Path, PathBuf},
};

use acacia_file_lock::FileLock;

#[path = "dev_bundle/cargo.rs"]
mod cargo;
#[path = "dev_bundle/dotnet.rs"]
mod dotnet;
#[path = "dev_bundle/error.rs"]
mod error;
#[path = "dev_bundle/file_ops.rs"]
mod file_ops;
#[path = "dev_bundle/finish.rs"]
mod finish;
#[path = "dev_bundle/native_libs.rs"]
mod native_libs;
#[path = "dev_bundle/options.rs"]
mod options;
#[path = "dev_bundle/package.rs"]
pub(crate) mod package;
#[path = "dev_bundle/plan.rs"]
mod plan;
#[path = "dev_bundle/platform.rs"]
mod platform;
#[path = "dev_bundle/process.rs"]
mod process;
#[path = "dev_bundle/project.rs"]
mod project;
#[path = "dev_bundle/sign.rs"]
mod sign;
#[path = "dev_bundle/stage.rs"]
mod stage;

use acacia_dev_support::require_tool_in_path;
use acacia_engine_packages::BundleArtifact;
use acacia_paths::install::{Bundle, InstallLayout, Tool};

use crate::target_platform::{BundleTargetPlatform, TargetPlatform};

#[cfg(test)]
use cargo::bundle_cargo_args;
use cargo::{build_bundle_bins, cargo_target_dir, run_engine_cargo_clean};
use dotnet::{ManagedBuild, build_dotnet, clean_dotnet, pinned_dotnet};
pub use error::BundleError;
use file_ops::remove_dir_if_exists;
pub(crate) use finish::finish_bundle_copy;
pub use native_libs::NativeLibsError;
use options::{BuildBundleOptions, print_build_bundle_help};
use package::{MacosPackageOptions, package_macos_app, package_tarball};
pub use plan::BuildSelectorSource;
pub(crate) use plan::selector_is_current;
use plan::{HEADED_APPS, prepare_bundle_plan};
use platform::HostPlatform;
pub use platform::{HostPlatformError, host_target_platform};
pub(crate) use sign::seal_dev_app;
use sign::{dev_identifier, sign_dev_binaries};
use stage::{
    AcaciaBundleStage, CliBundleStage, stage_cli_bundle, stage_linux_acacia_bundle, stage_macos_acacia_bundle,
};
pub use stage::{macos_editor_helper_app_path, macos_editor_helper_executable_path};

/// What a staging pass produced, so the optional packaging pass knows whether to
/// build a signed DMG (a macOS `.app`) or a `.tar.gz` (any directory tree).
enum StagedBundle {
    MacosApp(PathBuf),
    Tree(PathBuf),
}

impl StagedBundle {
    fn path(&self) -> &std::path::Path {
        match self {
            Self::MacosApp(path) | Self::Tree(path) => path,
        }
    }
}

#[derive(Debug)]
pub struct BuildBundleOutput {
    pub bundle_path: PathBuf,
    pub package_path: Option<PathBuf>,
    pub selector_source: BuildSelectorSource,
    pub canonical_selector: String,
    pub resolved_packages: Vec<String>,
    pub target_platform: String,
    pub target_is_host: bool,
    _stage_lock: BundleStageLock,
}

#[derive(Debug)]
struct BundleStageLock {
    _lock: FileLock,
}

impl BundleStageLock {
    fn acquire(output: &Path) -> Result<Self, BundleError> {
        fs::create_dir_all(output).map_err(|source| BundleError::CreateStageLockDir {
            path: output.to_path_buf(),
            source,
        })?;
        let lock_path = output.join(".acacia-dev-bundle.lock");
        let create_lock = match fs::symlink_metadata(&lock_path) {
            Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => false,
            Ok(_) => {
                return Err(BundleError::InvalidStageLockFile { path: lock_path });
            }
            Err(err) if err.kind() == ErrorKind::NotFound => true,
            Err(source) => {
                return Err(BundleError::InspectStageLock {
                    path: lock_path,
                    source,
                });
            }
        };
        let mut options = OpenOptions::new();
        options.read(true).write(true);
        if create_lock {
            options.create_new(true);
        }
        let file = options.open(&lock_path).map_err(|source| BundleError::OpenStageLock {
            path: lock_path.clone(),
            source,
        })?;
        let metadata = fs::symlink_metadata(&lock_path).map_err(|source| BundleError::InspectStageLock {
            path: lock_path.clone(),
            source,
        })?;
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err(BundleError::InvalidStageLockFile { path: lock_path });
        }
        let lock = FileLock::try_lock(file).map_err(|source| BundleError::AcquireStageLock {
            path: lock_path,
            source,
        })?;
        Ok(Self { _lock: lock })
    }
}

pub fn cmd_build_bundle(args: Vec<String>, overrides: acacia_build::EnvOverrides) -> Result<(), BundleError> {
    let options = BuildBundleOptions::parse(args)?;
    if options.help {
        print_build_bundle_help();
        return Ok(());
    }
    let output = build_bundle_with_options(options, overrides, true)?;
    println!("bundle: {}", output.bundle_path.display());
    if let Some(package_path) = output.package_path {
        println!("package: {}", package_path.display());
    }
    Ok(())
}

/// Build and stage a bundle; the player builds take `overrides`, the user
/// overrides the entry point read.
pub fn build_bundle(
    args: Vec<String>,
    overrides: acacia_build::EnvOverrides,
) -> Result<BuildBundleOutput, BundleError> {
    let options = BuildBundleOptions::parse(args)?;
    if options.help {
        return Err(BundleError::HelpUnsupportedInLibrary);
    }
    build_bundle_with_options(options, overrides, false)
}

fn build_bundle_with_options(
    options: BuildBundleOptions,
    overrides: acacia_build::EnvOverrides,
    report_plan: bool,
) -> Result<BuildBundleOutput, BundleError> {
    let root = acacia_dev_support::workspace_root()?;
    let output = acacia_paths::engine_output_root(&root)?;
    let stage_lock = BundleStageLock::acquire(&output)?;
    let profile = if options.release { "release" } else { "debug" };
    let plan = prepare_bundle_plan(&root, &output, profile, &options.selector)?;
    let managed = ManagedBuild {
        config: if options.release { "Release" } else { "Debug" },
        defines: &plan.managed_defines,
    };
    let platform = HostPlatform::detect()?;
    let (target, target_is_host) = platform.target(options.target_platform)?;

    if report_plan {
        println!(
            "selection: {} {} ({} packages)",
            plan.selector_source.as_str(),
            plan.canonical_selector,
            plan.resolved_packages.len()
        );
        println!("packages: {}", plan.resolved_packages.join(", "));
        println!("target: {}{}", target.id(), if target_is_host { " (host)" } else { "" });
    }

    require_tool_in_path("cargo")?;
    let headed = requires_headed_app(&plan.artifacts);
    require_headed_app_packages(&root, options.release, headed)?;
    let package_options = validate_packaging_options(&options, platform, headed, &overrides)?;
    let app_dir = macos_app_dir(&output);

    if options.clean {
        remove_dir_if_exists(&app_dir)?;
        remove_dir_if_exists(&output.join("dev-app/acacia-launcher-app.app"))?;
        for target in [
            TargetPlatform::Fedora,
            TargetPlatform::MacOS,
            TargetPlatform::SteamOS,
            TargetPlatform::Ubuntu,
        ] {
            remove_dir_if_exists(&target_bundle_dir(&output, target))?;
        }
        if requires_dotnet(&plan.artifacts) {
            clean_dotnet(&pinned_dotnet, &root, managed, &plan.artifacts)?;
        }
        for package in cargo_packages_for_artifacts(&plan.artifacts) {
            run_engine_cargo_clean(&root, &output, package)?;
        }
    }

    let engine_identity = acacia_engine_identity::capture::from_source(&root)?;
    println!("engine: {engine_identity}");
    build_dotnet(&pinned_dotnet, &root, managed, &plan.artifacts)?;
    build_bundle_bins(&root, &output, options.release, &plan, &engine_identity)?;
    acacia_engine_identity::capture::require_unchanged(&root, &engine_identity)?;

    let cargo_profile_dir = cargo_target_dir(&root, &output).join(profile);
    let test_runtime = cargo_profile_dir.join(acacia_paths::install::test_runtime_library_name());
    let cargo_output = InstallLayout::Flat(cargo_profile_dir);
    let cli_bin = cargo_output.tool(Tool::Cli);
    let import_worker_bin = cargo_output.tool(Tool::ImportWorker);
    remove_alternate_macos_stage(&output, &app_dir, target, headed)?;
    let staged = if headed {
        let editor_options = acacia_build::build::BuildOptions {
            native_plugin_features: [(
                "editor-app".to_owned(),
                acacia_project::native_plugin_features::NativePluginFeatures {
                    default_features: false,
                    features: plan.cargo_features.clone(),
                },
            )]
            .into(),
            overrides: overrides.clone(),
            ..Default::default()
        };
        let editor = project::build_application(
            &root,
            &output,
            HEADED_APPS[0],
            options.release,
            &import_worker_bin,
            editor_options,
        )?;
        let launcher = project::build_application(
            &root,
            &output,
            HEADED_APPS[1],
            options.release,
            &import_worker_bin,
            acacia_build::build::BuildOptions {
                overrides: overrides.clone(),
                ..Default::default()
            },
        )?;
        acacia_engine_identity::capture::require_unchanged(&root, &engine_identity)?;
        let play_child_bin = cargo_output.tool(Tool::PlayChild);
        let stage = AcaciaBundleStage {
            identity: &engine_identity,
            root: &root,
            launcher_bin: &launcher.executable,
            launcher_payload: &launcher.payload,
            editor_bin: &editor.executable,
            editor_payload: &editor.payload,
            play_child_bin: &play_child_bin,
            cli_bin: &cli_bin,
            import_worker_bin: &import_worker_bin,
            managed,
            test_runtime: &test_runtime,
            manifest_path: &plan.manifest_path,
            artifacts: &plan.artifacts,
        };
        match target {
            TargetPlatform::MacOS => {
                stage_macos_acacia_bundle(&app_dir, stage)?;
                // TCC keys an app's grant on (CFBundleIdentifier, designated
                // requirement). The launcher remains `dev.acacia`, while the
                // nested editor helper is `dev.acacia.editor`, so camera and
                // folder grants are now keyed separately. Existing users will
                // be prompted once as the editor moves off the launcher's
                // identity; stable identifiers then preserve each app's grants
                // across rebuilds.
                sign_dev_binaries(
                    &output,
                    &[
                        (
                            &Bundle::macos(app_dir.join("Contents")).tool(Tool::Launcher),
                            dev_identifier(Tool::Launcher),
                        ),
                        (
                            &macos_editor_helper_executable_path(&app_dir),
                            dev_identifier(Tool::Editor),
                        ),
                        (play_child_bin.as_path(), dev_identifier(Tool::PlayChild)),
                        (cli_bin.as_path(), dev_identifier(Tool::Cli)),
                        (import_worker_bin.as_path(), dev_identifier(Tool::ImportWorker)),
                    ],
                )?;
                StagedBundle::MacosApp(app_dir)
            }
            target if target.is_linux() => {
                let bundle_dir = target_bundle_dir(&output, target);
                stage_linux_acacia_bundle(&bundle_dir, stage)?;
                StagedBundle::Tree(bundle_dir)
            }
            _ => unreachable!("target was validated before staging"),
        }
    } else {
        let bundle_dir = target_bundle_dir(&output, target);
        stage_cli_bundle(
            &bundle_dir,
            CliBundleStage {
                identity: &engine_identity,
                root: &root,
                cli_bin: &cli_bin,
                import_worker_bin: &import_worker_bin,
                managed,
                test_runtime: &test_runtime,
                artifacts: &plan.artifacts,
            },
        )?;
        if signs_headless_tools(target) {
            // Same stable-identity signing for the headless macOS CLI bundle so
            // its TCC grants survive rebuilds.
            sign_dev_binaries(
                &output,
                &[
                    (cli_bin.as_path(), dev_identifier(Tool::Cli)),
                    (import_worker_bin.as_path(), dev_identifier(Tool::ImportWorker)),
                ],
            )?;
        }
        StagedBundle::Tree(bundle_dir)
    };
    let package_path = if options.package {
        let artifact = match &staged {
            StagedBundle::MacosApp(app) => package_macos_app(
                &output,
                app,
                &package_options.expect("headed macOS package options were validated"),
            )?,
            StagedBundle::Tree(bundle_dir) => package_tarball(&output, bundle_dir, target)?,
        };
        Some(artifact)
    } else {
        None
    };
    Ok(BuildBundleOutput {
        bundle_path: staged.path().to_path_buf(),
        package_path,
        selector_source: plan.selector_source,
        canonical_selector: plan.canonical_selector,
        resolved_packages: plan.resolved_packages,
        target_platform: target.id().to_string(),
        target_is_host,
        _stage_lock: stage_lock,
    })
}

/// Headed macOS staging and the tool applications' builds, under the engine
/// output root `output`. Spotlight skips a `.noindex` directory, so the app
/// bundles in it are never offered as another Acacia to launch.
fn app_stage_dir(output: &Path) -> PathBuf {
    output.join("dev-app.noindex")
}

fn macos_app_dir(output: &Path) -> PathBuf {
    app_stage_dir(output).join("acacia.app")
}

fn target_bundle_dir(output: &Path, target: TargetPlatform) -> PathBuf {
    output.join("dev-bundle").join(format!("acacia-{}", target.id()))
}

fn signs_headless_tools(target: TargetPlatform) -> bool {
    target == TargetPlatform::MacOS
}

fn remove_alternate_macos_stage(
    output: &Path,
    app_dir: &Path,
    target: TargetPlatform,
    headed: bool,
) -> Result<(), BundleError> {
    if target != TargetPlatform::MacOS {
        return Ok(());
    }
    if headed {
        remove_dir_if_exists(&target_bundle_dir(output, target))
    } else {
        remove_dir_if_exists(app_dir)
    }
}

fn validate_packaging_options<'a>(
    options: &'a BuildBundleOptions,
    platform: HostPlatform,
    headed: bool,
    overrides: &'a acacia_build::EnvOverrides,
) -> Result<Option<MacosPackageOptions<'a>>, BundleError> {
    let has_macos_options = options.signing_identity.is_some() || options.notarize_profile.is_some();
    if has_macos_options && !options.package {
        return Err(BundleError::MacosOptionsRequirePackage);
    }
    if options.package && platform.is_macos() && !headed {
        return Err(BundleError::HeadlessMacosPackageUnsupported);
    }
    if has_macos_options && !platform.is_macos() {
        return Err(BundleError::MacosOptionsRequireMacosHost);
    }
    if options.package && platform.is_macos() && headed {
        return MacosPackageOptions::for_package(
            options.signing_identity.as_deref(),
            options.notarize_profile.as_deref(),
            overrides,
        )
        .map(Some);
    }
    Ok(None)
}

fn requires_dotnet(artifacts: &[BundleArtifact]) -> bool {
    artifacts.contains(&BundleArtifact::ManagedEngine) || artifacts.contains(&BundleArtifact::ManagedEditor)
}

fn requires_headed_app(artifacts: &[BundleArtifact]) -> bool {
    artifacts.contains(&BundleArtifact::EditorApp) || artifacts.contains(&BundleArtifact::Launcher)
}

/// Validate that every headed tool application's enabled engine packages are
/// compiled into this tool's `acacia-build` before any cargo or .NET build.
fn require_headed_app_packages(root: &Path, release: bool, headed: bool) -> Result<(), BundleError> {
    if headed {
        project::preflight_headed_applications(root, release)?;
    }
    Ok(())
}

fn cargo_packages_for_artifacts(artifacts: &[BundleArtifact]) -> Vec<&'static str> {
    let mut packages = Vec::new();
    if artifacts.contains(&BundleArtifact::EditorApp) {
        packages.push("acacia-play-child");
    }
    if artifacts.contains(&BundleArtifact::Cli) {
        packages.push("acacia-cli");
    }
    if artifacts.contains(&BundleArtifact::Cli) || artifacts.contains(&BundleArtifact::EditorApp) {
        packages.push("acacia-import");
    }
    packages
}

#[cfg(test)]
#[path = "tests/dev_bundle/mod.rs"]
mod tests;

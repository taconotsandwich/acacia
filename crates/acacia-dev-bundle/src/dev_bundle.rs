use std::{env, path::PathBuf};

#[path = "dev_bundle/cargo.rs"]
mod cargo;
#[path = "dev_bundle/dotnet.rs"]
mod dotnet;
#[path = "dev_bundle/file_ops.rs"]
mod file_ops;
#[path = "dev_bundle/options.rs"]
mod options;
#[path = "dev_bundle/package.rs"]
mod package;
#[path = "dev_bundle/plan.rs"]
mod plan;
#[path = "dev_bundle/process.rs"]
mod process;
#[path = "dev_bundle/stage.rs"]
mod stage;

use acacia_engine_packages::BundleArtifact;

#[cfg(test)]
use cargo::bundle_cargo_args;
use cargo::{binary_name, build_bundle_bins, cargo_target_dir};
use dotnet::{build_dotnet, clean_dotnet};
use file_ops::remove_dir_if_exists;
use options::{print_build_bundle_help, BuildBundleOptions, DesktopTargetPlatform};
use package::{package_macos_app, package_tarball, MacosPackageOptions};
use plan::prepare_bundle_plan;
use process::{require_tool_in_path, run_status};
use stage::{stage_cli_bundle, stage_linux_acacia_bundle, stage_macos_acacia_bundle};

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum HostPlatform {
    MacOs,
    Linux,
}

impl HostPlatform {
    fn detect() -> Result<Self, String> {
        match env::consts::OS {
            "macos" => {
                if env::consts::ARCH != "aarch64" {
                    return Err(format!(
                        "macOS builds require Apple Silicon arm64, got {}",
                        env::consts::ARCH
                    ));
                }
                Ok(Self::MacOs)
            }
            "linux" => Ok(Self::Linux),
            other => Err(format!(
                "unsupported OS: {other}. Supported build hosts are Fedora, Ubuntu, SteamOS, and Apple Silicon macOS."
            )),
        }
    }

    fn validate_target(self, target: DesktopTargetPlatform) -> Result<(), String> {
        match (self, target) {
            (Self::MacOs, DesktopTargetPlatform::MacOs) => Ok(()),
            (Self::Linux, target) if target.is_linux() => Ok(()),
            (Self::MacOs, target) if target.is_linux() => Err(format!(
                "target platform '{}' is a Linux desktop bundle and must be built on a Linux host",
                target.id()
            )),
            (Self::Linux, DesktopTargetPlatform::MacOs) => {
                Err("target platform 'macos' must be built on Apple Silicon macOS".to_string())
            }
            _ => Err(format!(
                "target platform '{}' is not supported on this host",
                target.id()
            )),
        }
    }
}

pub fn cmd_build_bundle(args: Vec<String>) -> Result<(), String> {
    let options = BuildBundleOptions::parse(args)?;
    if options.help {
        print_build_bundle_help();
        return Ok(());
    }
    let root = workspace_root()?;
    require_tool_in_path("cargo")?;
    let profile = if options.release { "release" } else { "debug" };
    let dotnet_config = if options.release { "Release" } else { "Debug" };
    let plan = prepare_bundle_plan(&root, profile, &options.engine_profile)?;

    if requires_dotnet(&plan.artifacts) {
        require_tool_in_path("dotnet")?;
    }
    let target = options.target_platform.ok_or_else(|| {
        "build-profile requires --target-platform fedora|steamos|ubuntu|macos".to_string()
    })?;
    let platform = HostPlatform::detect()?;
    platform.validate_target(target)?;
    let headed = requires_headed_app(&plan.artifacts);
    validate_packaging_options(&options, platform, headed)?;
    let app_dir = root.join("target/dev-app/acacia.app");

    if options.clean {
        remove_dir_if_exists(&app_dir)?;
        remove_dir_if_exists(&root.join("target/dev-app/acacia-launcher.app"))?;
        for target in [
            DesktopTargetPlatform::Fedora,
            DesktopTargetPlatform::MacOs,
            DesktopTargetPlatform::SteamOs,
            DesktopTargetPlatform::Ubuntu,
        ] {
            remove_dir_if_exists(&target_bundle_dir(&root, target))?;
        }
        if requires_dotnet(&plan.artifacts) {
            clean_dotnet(&root, dotnet_config, &plan.artifacts)?;
        }
        for package in cargo_packages_for_artifacts(&plan.artifacts) {
            run_status(
                &root,
                "cargo",
                &[
                    "clean".to_string(),
                    "-p".to_string(),
                    (*package).to_string(),
                ],
            )?;
        }
    }

    build_dotnet(&root, dotnet_config, &plan.managed_defines, &plan.artifacts)?;
    build_bundle_bins(
        &root,
        options.release,
        &plan.cargo_features,
        &plan.artifacts,
    )?;

    let profile_dir = cargo_target_dir(&root).join(profile);
    let cli_bin = profile_dir.join(binary_name("acacia"));
    remove_alternate_macos_stage(&root, &app_dir, target, headed)?;
    let staged = if headed {
        let editor_bin = profile_dir.join(binary_name("acacia-editor-shell"));
        let launcher_bin = profile_dir.join(binary_name("acacia-launcher"));
        match target {
            DesktopTargetPlatform::MacOs => {
                stage_macos_acacia_bundle(
                    &root,
                    &app_dir,
                    &launcher_bin,
                    &editor_bin,
                    &cli_bin,
                    dotnet_config,
                    &plan.manifest_path,
                    &plan.artifacts,
                )?;
                StagedBundle::MacosApp(app_dir)
            }
            target if target.is_linux() => {
                let bundle_dir = target_bundle_dir(&root, target);
                stage_linux_acacia_bundle(
                    &root,
                    &bundle_dir,
                    &launcher_bin,
                    &editor_bin,
                    &cli_bin,
                    dotnet_config,
                    &plan.manifest_path,
                    &plan.artifacts,
                )?;
                StagedBundle::Tree(bundle_dir)
            }
            _ => unreachable!("target was validated before staging"),
        }
    } else {
        let bundle_dir = target_bundle_dir(&root, target);
        stage_cli_bundle(&root, &bundle_dir, &cli_bin, dotnet_config, &plan.artifacts)?;
        StagedBundle::Tree(bundle_dir)
    };
    println!("bundle: {}", staged.path().display());

    if options.package {
        let artifact = match &staged {
            StagedBundle::MacosApp(app) => package_macos_app(
                &root,
                app,
                &MacosPackageOptions {
                    signing_identity: options.signing_identity(),
                    notarize_profile: options.notarize_profile.as_deref(),
                },
            )?,
            StagedBundle::Tree(bundle_dir) => package_tarball(&root, bundle_dir, target)?,
        };
        println!("package: {}", artifact.display());
    }
    Ok(())
}

fn target_bundle_dir(root: &std::path::Path, target: DesktopTargetPlatform) -> PathBuf {
    root.join("target/dev-bundle")
        .join(format!("acacia-{}", target.id()))
}

fn remove_alternate_macos_stage(
    root: &std::path::Path,
    app_dir: &std::path::Path,
    target: DesktopTargetPlatform,
    headed: bool,
) -> Result<(), String> {
    if target != DesktopTargetPlatform::MacOs {
        return Ok(());
    }
    if headed {
        remove_dir_if_exists(&target_bundle_dir(root, target))
    } else {
        remove_dir_if_exists(app_dir)
    }
}

fn validate_packaging_options(
    options: &BuildBundleOptions,
    platform: HostPlatform,
    headed: bool,
) -> Result<(), String> {
    let has_macos_options =
        options.signing_identity.is_some() || options.notarize_profile.is_some();
    if has_macos_options && !options.package {
        return Err("--signing-identity and --notarize-profile require --package".to_string());
    }
    if options.package && platform == HostPlatform::MacOs && !headed {
        return Err(
            "--package is not supported for headless macOS bundles; stage without --package or build a headed .app"
                .to_string(),
        );
    }
    if has_macos_options && platform != HostPlatform::MacOs {
        return Err(
            "--signing-identity and --notarize-profile are only valid for headed macOS .app packages"
                .to_string(),
        );
    }
    if options.notarize_profile.is_some() && options.signing_identity() == "-" {
        return Err("--notarize-profile requires a non-ad-hoc --signing-identity".to_string());
    }
    Ok(())
}

fn requires_dotnet(artifacts: &[BundleArtifact]) -> bool {
    artifacts.contains(&BundleArtifact::ManagedEngine)
        || artifacts.contains(&BundleArtifact::ManagedEditor)
}

fn requires_headed_app(artifacts: &[BundleArtifact]) -> bool {
    artifacts.contains(&BundleArtifact::EditorShell)
        || artifacts.contains(&BundleArtifact::Launcher)
}

fn cargo_packages_for_artifacts(artifacts: &[BundleArtifact]) -> Vec<&'static str> {
    let mut packages = Vec::new();
    if artifacts.contains(&BundleArtifact::EditorShell) {
        packages.push("acacia-editor-shell");
    }
    if artifacts.contains(&BundleArtifact::Launcher) {
        packages.push("acacia-launcher");
    }
    if artifacts.contains(&BundleArtifact::Cli) {
        packages.push("acacia-cli");
    }
    packages
}

fn workspace_root() -> Result<PathBuf, String> {
    let mut dir = env::current_dir().map_err(|err| err.to_string())?;
    loop {
        let manifest = dir.join("Cargo.toml");
        if manifest.exists() {
            let text = std::fs::read_to_string(&manifest)
                .map_err(|err| format!("read {}: {err}", manifest.display()))?;
            if text.contains("[workspace]") {
                return Ok(dir);
            }
        }
        if !dir.pop() {
            return Err("could not find workspace Cargo.toml".to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_bundle_options_default_to_full_debug_package_profile() {
        let options = BuildBundleOptions::parse(Vec::new()).unwrap();

        assert!(!options.clean);
        assert!(!options.release);
        assert_eq!(options.engine_profile, "full");
        assert_eq!(options.target_platform, None);
        assert!(!options.help);
    }

    #[test]
    fn build_bundle_options_parse_engine_profile_release_clean() {
        let options = BuildBundleOptions::parse(vec![
            "--engine-profile".to_string(),
            "profiles/server.toml".to_string(),
            "--release".to_string(),
            "--clean".to_string(),
        ])
        .unwrap();

        assert!(options.clean);
        assert!(options.release);
        assert_eq!(options.engine_profile, "profiles/server.toml");
        assert_eq!(options.target_platform, None);
        assert!(!options.help);
    }

    #[test]
    fn build_bundle_options_parse_target_platform() {
        let options =
            BuildBundleOptions::parse(vec!["--target-platform=steamos".to_string()]).unwrap();

        assert_eq!(
            options.target_platform,
            Some(DesktopTargetPlatform::SteamOs)
        );
    }

    #[test]
    fn build_bundle_options_default_to_staging_only_no_packaging() {
        let options = BuildBundleOptions::parse(Vec::new()).unwrap();

        assert!(!options.package);
        assert_eq!(options.signing_identity, None);
        assert_eq!(options.notarize_profile, None);
        // With no identity, packaging falls back to ad-hoc signing.
        assert_eq!(options.signing_identity(), "-");
    }

    #[test]
    fn build_bundle_options_parse_packaging_flags() {
        let options = BuildBundleOptions::parse(vec![
            "--package".to_string(),
            "--signing-identity".to_string(),
            "Developer ID Application: Acacia".to_string(),
            "--notarize-profile=acacia-notary".to_string(),
        ])
        .unwrap();

        assert!(options.package);
        assert!(
            options.release,
            "packaging must always use release artifacts"
        );
        assert_eq!(
            options.signing_identity(),
            "Developer ID Application: Acacia"
        );
        assert_eq!(options.notarize_profile.as_deref(), Some("acacia-notary"));
    }

    #[test]
    fn packaging_options_reject_ignored_signing_flags() {
        let without_package = BuildBundleOptions::parse(vec![
            "--signing-identity=Developer ID Application: Acacia".to_string(),
        ])
        .unwrap();
        assert!(
            validate_packaging_options(&without_package, HostPlatform::MacOs, true)
                .unwrap_err()
                .contains("require --package")
        );

        let linux = BuildBundleOptions::parse(vec![
            "--package".to_string(),
            "--signing-identity=Developer ID Application: Acacia".to_string(),
        ])
        .unwrap();
        assert!(
            validate_packaging_options(&linux, HostPlatform::Linux, true)
                .unwrap_err()
                .contains("only valid for headed macOS")
        );
    }

    #[test]
    fn packaging_options_reject_unsupported_macos_headless_package() {
        let options = BuildBundleOptions::parse(vec!["--package".to_string()]).unwrap();

        assert!(
            validate_packaging_options(&options, HostPlatform::MacOs, false)
                .unwrap_err()
                .contains("not supported for headless macOS")
        );
    }

    #[test]
    fn packaging_options_require_real_identity_for_notarization() {
        let options = BuildBundleOptions::parse(vec![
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
        let options = BuildBundleOptions::parse(vec!["--package".to_string()]).unwrap();

        validate_packaging_options(&options, HostPlatform::MacOs, true).unwrap();
        validate_packaging_options(&options, HostPlatform::Linux, false).unwrap();
    }

    #[test]
    fn macos_profile_transition_removes_the_alternate_stage_shape() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let app_dir = root.join("target/dev-app/acacia.app");
        let tree_dir = target_bundle_dir(root, DesktopTargetPlatform::MacOs);
        std::fs::create_dir_all(&app_dir).unwrap();
        std::fs::create_dir_all(&tree_dir).unwrap();

        remove_alternate_macos_stage(root, &app_dir, DesktopTargetPlatform::MacOs, true).unwrap();
        assert!(app_dir.is_dir());
        assert!(!tree_dir.exists());

        std::fs::create_dir_all(&tree_dir).unwrap();
        remove_alternate_macos_stage(root, &app_dir, DesktopTargetPlatform::MacOs, false).unwrap();
        assert!(!app_dir.exists());
        assert!(tree_dir.is_dir());
    }

    #[test]
    fn build_bundle_options_reject_removed_bundle_profile_flag() {
        let err =
            BuildBundleOptions::parse(vec!["--bundle-profile=mobile".to_string()]).unwrap_err();

        assert!(err.contains("unknown build-bundle option"));
    }

    #[test]
    fn build_bundle_options_reject_unknown_target_platform() {
        let err =
            BuildBundleOptions::parse(vec!["--target-platform".to_string(), "arch".to_string()])
                .unwrap_err();

        assert!(err.contains("unknown target platform"));
    }

    #[test]
    fn target_bundle_dir_is_target_specific() {
        let root = std::path::Path::new("/repo");

        assert_eq!(
            target_bundle_dir(root, DesktopTargetPlatform::Fedora),
            root.join("target/dev-bundle/acacia-fedora")
        );
        assert_eq!(
            target_bundle_dir(root, DesktopTargetPlatform::MacOs),
            root.join("target/dev-bundle/acacia-macos")
        );
        assert_eq!(
            target_bundle_dir(root, DesktopTargetPlatform::SteamOs),
            root.join("target/dev-bundle/acacia-steamos")
        );
        assert_eq!(
            target_bundle_dir(root, DesktopTargetPlatform::Ubuntu),
            root.join("target/dev-bundle/acacia-ubuntu")
        );
    }

    #[test]
    fn package_artifact_plan_is_split_from_command_runner() {
        let dev_bundle_src = include_str!("dev_bundle.rs");
        let command_runner_src = dev_bundle_src
            .split("#[cfg(test)]")
            .next()
            .expect("dev bundle source prefix");
        let plan_src = include_str!("dev_bundle/plan.rs");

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
            .contains(&"editor-package-acacia-render".to_string()));

        let manifest_text = std::fs::read_to_string(&plan.manifest_path).unwrap();
        let manifest = serde_json::from_str::<acacia_engine_packages::EditorPackageBuildManifest>(
            &manifest_text,
        )
        .unwrap();
        assert_eq!(manifest.mode, "custom");
        assert!(manifest.requested.contains(&"acacia-editor".to_string()));
        assert!(manifest.enabled.contains(&"acacia-editor".to_string()));
        assert!(!manifest.enabled.contains(&"acacia-render".to_string()));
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
                    "editor-package-acacia-render3d".to_string(),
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
                "acacia-editor-shell/editor-package-acacia-render3d,acacia-editor-shell/editor-package-acacia-ui,acacia-cli/full",
            ]
        );
    }

    /// The staged macOS `.app` must use the launcher binary itself as its
    /// `CFBundleExecutable` (`Contents/MacOS/acacia`), never a generated bash
    /// wrapper: a script main executable cannot carry a hardened-runtime
    /// signature and the old wrapper's hardcoded `cd "{dev root}"` pinned the
    /// app to the build machine. The editor shell resolves as a sibling of the
    /// entry, which is what the launcher's `current_exe`-relative resolution
    /// relies on.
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
        std::fs::write(&launcher_bin, b"LAUNCHER-MACHO").unwrap();
        std::fs::write(&editor_bin, b"EDITOR-SHELL").unwrap();
        std::fs::write(&cli_bin, b"CLI").unwrap();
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
            root,
            &app_dir,
            &launcher_bin,
            &editor_bin,
            &cli_bin,
            "Debug",
            &manifest_path,
            &[],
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

        // The editor shell, the launcher alias, and the full CLI all resolve as
        // siblings of the entry (exe-relative resolution).
        assert_eq!(
            std::fs::read_link(macos_dir.join("acacia-launcher")).unwrap(),
            launcher_bin
        );
        assert_eq!(
            std::fs::read_link(macos_dir.join("acacia-editor-shell")).unwrap(),
            editor_bin
        );
        assert_eq!(
            std::fs::read_link(macos_dir.join("acacia-cli")).unwrap(),
            cli_bin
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
        std::fs::write(&launcher_bin, b"LAUNCHER").unwrap();
        std::fs::write(&editor_bin, b"EDITOR-SHELL").unwrap();
        std::fs::write(&cli_bin, b"CLI").unwrap();
        std::fs::create_dir_all(root.join("samples")).unwrap();
        let manifest_path = root.join("editor-package-build.json");
        std::fs::write(&manifest_path, b"{}").unwrap();
        let bundle_dir = root.join("target/dev-bundle/acacia-fedora");
        let stale_bin = bundle_dir.join("bin");
        std::fs::create_dir_all(&stale_bin).unwrap();
        std::fs::write(stale_bin.join("acacia-editor"), b"OLD-DISPATCHER").unwrap();

        stage_linux_acacia_bundle(
            root,
            &bundle_dir,
            &launcher_bin,
            &editor_bin,
            &cli_bin,
            "Debug",
            &manifest_path,
            &[],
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
        std::fs::write(&launcher_bin, b"LAUNCHER").unwrap();
        std::fs::write(&editor_bin, b"EDITOR-SHELL").unwrap();
        std::fs::write(&cli_bin, b"CLI").unwrap();
        std::fs::create_dir_all(root.join("samples")).unwrap();
        let manifest_path = root.join("editor-package-build.json");
        std::fs::write(&manifest_path, b"{}").unwrap();
        let app_dir = root.join("target/dev-app/acacia.app");

        stage_macos_acacia_bundle(
            root,
            &app_dir,
            &launcher_bin,
            &editor_bin,
            &cli_bin,
            "Debug",
            &manifest_path,
            &[],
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
        std::fs::write(&launcher_bin, b"LAUNCHER").unwrap();
        std::fs::write(&editor_bin, b"EDITOR-SHELL").unwrap();
        std::fs::write(&cli_bin, b"CLI").unwrap();
        std::fs::create_dir_all(root.join("samples")).unwrap();
        let manifest_path = root.join("editor-package-build.json");
        std::fs::write(&manifest_path, b"{}").unwrap();
        let bundle_dir = root.join("target/dev-bundle/acacia-fedora");

        stage_linux_acacia_bundle(
            root,
            &bundle_dir,
            &launcher_bin,
            &editor_bin,
            &cli_bin,
            "Debug",
            &manifest_path,
            &[],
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
        std::fs::write(&cli_bin, b"CLI").unwrap();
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

        stage_cli_bundle(root, &bundle_dir, &cli_bin, "Debug", &[BundleArtifact::Cli]).unwrap();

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
}

use std::{env, path::PathBuf};

#[path = "dev_bundle/cargo.rs"]
mod cargo;
#[path = "dev_bundle/dotnet.rs"]
mod dotnet;
#[path = "dev_bundle/file_ops.rs"]
mod file_ops;
#[path = "dev_bundle/options.rs"]
mod options;
#[path = "dev_bundle/plan.rs"]
mod plan;
#[path = "dev_bundle/process.rs"]
mod process;
#[path = "dev_bundle/stage.rs"]
mod stage;

use cargo::{binary_name, build_cli_bin, build_desktop_bins, cargo_target_dir, CliBundleFeatures};
#[cfg(test)]
use cargo::{cli_bundle_cargo_args, desktop_bundle_cargo_args};
use dotnet::{build_dotnet, clean_dotnet};
use file_ops::remove_dir_if_exists;
use options::{print_build_bundle_help, BuildBundleOptions, BundleProfile};
use plan::prepare_bundle_editor_plan;
use process::{require_tool_in_path, run_status};
use stage::{stage_headless_cli_bundle, stage_linux_acacia_bundle, stage_macos_acacia_bundle};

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
                "unsupported OS: {other}. Supported hosts are Fedora, Ubuntu, SteamOS, and Apple Silicon macOS."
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
    if options.bundle_profile == BundleProfile::Desktop {
        require_tool_in_path("dotnet")?;
    }
    let profile = if options.release { "release" } else { "debug" };
    let dotnet_config = if options.release { "Release" } else { "Debug" };
    let app_dir = root.join("target/dev-app/acacia.app");
    let linux_bundle_dir = root.join("target/dev-bundle/acacia");
    let headless_bundle_dir = root.join("target/dev-bundle/acacia-headless");

    if options.clean {
        remove_dir_if_exists(&app_dir)?;
        remove_dir_if_exists(&root.join("target/dev-app/acacia-launcher.app"))?;
        remove_dir_if_exists(&linux_bundle_dir)?;
        remove_dir_if_exists(&headless_bundle_dir)?;
        if options.bundle_profile == BundleProfile::Desktop {
            clean_dotnet(&root, dotnet_config)?;
        }
        let packages: &[&str] = match options.bundle_profile {
            BundleProfile::Desktop => &["acacia-editor-shell", "acacia-launcher", "acacia-cli"],
            BundleProfile::Headless => &["acacia-cli"],
        };
        for package in packages {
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

    match options.bundle_profile {
        BundleProfile::Desktop => {
            let platform = HostPlatform::detect()?;
            let plan = prepare_bundle_editor_plan(&root, profile, &options.engine_packages)?;
            build_dotnet(&root, dotnet_config, &plan.managed_defines)?;
            build_desktop_bins(&root, options.release, &plan.cargo_features)?;

            let profile_dir = cargo_target_dir(&root).join(profile);
            let editor_bin = profile_dir.join(binary_name("acacia-editor-shell"));
            let launcher_bin = profile_dir.join(binary_name("acacia-launcher"));
            let cli_bin = profile_dir.join(binary_name("acacia"));
            match platform {
                HostPlatform::MacOs => {
                    stage_macos_acacia_bundle(
                        &root,
                        &app_dir,
                        &launcher_bin,
                        &editor_bin,
                        &cli_bin,
                        dotnet_config,
                        &plan.manifest_path,
                    )?;
                    println!("bundle: {}", app_dir.display());
                }
                HostPlatform::Linux => {
                    stage_linux_acacia_bundle(
                        &root,
                        &linux_bundle_dir,
                        &launcher_bin,
                        &editor_bin,
                        &cli_bin,
                        dotnet_config,
                        &plan.manifest_path,
                    )?;
                    println!("bundle: {}", linux_bundle_dir.display());
                }
            }
        }
        BundleProfile::Headless => {
            build_cli_bin(&root, options.release, CliBundleFeatures::HeadlessBuild)?;
            let cli_bin = cargo_target_dir(&root)
                .join(profile)
                .join(binary_name("acacia"));
            stage_headless_cli_bundle(&headless_bundle_dir, &cli_bin)?;
            println!("bundle: {}", headless_bundle_dir.display());
        }
    }
    Ok(())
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
    fn build_bundle_options_default_to_desktop_full_debug() {
        let options = BuildBundleOptions::parse(Vec::new()).unwrap();

        assert!(!options.clean);
        assert!(!options.release);
        assert_eq!(options.engine_packages, "full");
        assert_eq!(options.bundle_profile, BundleProfile::Desktop);
        assert!(!options.help);
    }

    #[test]
    fn build_bundle_options_parse_headless_release_clean() {
        let options = BuildBundleOptions::parse(vec![
            "--bundle-profile=headless".to_string(),
            "--engine-packages".to_string(),
            "core".to_string(),
            "--release".to_string(),
            "--clean".to_string(),
        ])
        .unwrap();

        assert!(options.clean);
        assert!(options.release);
        assert_eq!(options.engine_packages, "core");
        assert_eq!(options.bundle_profile, BundleProfile::Headless);
        assert!(!options.help);
    }

    #[test]
    fn build_bundle_options_reject_unknown_profile() {
        let err =
            BuildBundleOptions::parse(vec!["--bundle-profile".to_string(), "mobile".to_string()])
                .unwrap_err();

        assert!(err.contains("unknown bundle profile"));
    }

    #[test]
    fn bundle_editor_plan_is_split_from_command_runner() {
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
            "prepare_bundle_editor_plan",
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
    fn desktop_cli_bundle_uses_full_feature_set() {
        assert_eq!(
            cli_bundle_cargo_args(false, CliBundleFeatures::Desktop),
            vec![
                "build",
                "-p",
                "acacia-cli",
                "--no-default-features",
                "--features",
                "full"
            ]
        );
    }

    #[test]
    fn desktop_bundle_builds_editor_launcher_and_cli_together() {
        assert_eq!(
            desktop_bundle_cargo_args(
                true,
                &[
                    "editor-package-acacia-render3d".to_string(),
                    "editor-package-acacia-ui".to_string(),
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

    #[test]
    fn headless_cli_bundle_uses_build_only_feature_set() {
        assert_eq!(
            cli_bundle_cargo_args(true, CliBundleFeatures::HeadlessBuild),
            vec![
                "build",
                "-p",
                "acacia-cli",
                "--no-default-features",
                "--release",
                "--features",
                "build"
            ]
        );
    }
}

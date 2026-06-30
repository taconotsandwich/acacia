use std::{
    env,
    path::{Path, PathBuf},
};

use acacia_engine_packages::{
    editor_build_profile_root, editor_cargo_features_for_packages,
    feature_sync::resolve_editor_build_plan, managed_engine_package_defines,
};

#[path = "dev_bundle/cargo.rs"]
mod cargo;
#[path = "dev_bundle/dotnet.rs"]
mod dotnet;
#[path = "dev_bundle/file_ops.rs"]
mod file_ops;
#[path = "dev_bundle/process.rs"]
mod process;
#[path = "dev_bundle/stage.rs"]
mod stage;

#[cfg(test)]
use cargo::cli_bundle_cargo_args;
use cargo::{
    binary_name, build_cli_bin, build_editor_shell, build_launcher_bin, cargo_target_dir,
    CliBundleFeatures,
};
use dotnet::{build_dotnet, clean_dotnet};
use file_ops::{remove_dir_if_exists, write_text_file};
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
            build_editor_shell(&root, options.release, &plan.cargo_features)?;
            build_launcher_bin(&root, options.release)?;
            build_cli_bin(&root, options.release, CliBundleFeatures::Desktop)?;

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BundleProfile {
    Desktop,
    Headless,
}

impl BundleProfile {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "desktop" => Ok(Self::Desktop),
            "headless" => Ok(Self::Headless),
            other => Err(format!(
                "unknown bundle profile '{other}'; expected desktop or headless"
            )),
        }
    }
}

#[derive(Debug)]
struct BuildBundleOptions {
    clean: bool,
    release: bool,
    engine_packages: String,
    bundle_profile: BundleProfile,
    help: bool,
}

impl Default for BuildBundleOptions {
    fn default() -> Self {
        Self {
            clean: false,
            release: false,
            engine_packages: "full".to_string(),
            bundle_profile: BundleProfile::Desktop,
            help: false,
        }
    }
}

impl BuildBundleOptions {
    fn parse(args: Vec<String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut index = 0;
        while index < args.len() {
            let arg = &args[index];
            match arg.as_str() {
                "--clean" => options.clean = true,
                "--release" => options.release = true,
                "-h" | "--help" | "help" => options.help = true,
                "--bundle-profile" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--bundle-profile requires a value".to_string())?;
                    options.bundle_profile = BundleProfile::parse(value)?;
                }
                value if value.starts_with("--bundle-profile=") => {
                    options.bundle_profile =
                        BundleProfile::parse(&value["--bundle-profile=".len()..])?;
                }
                "--engine-packages" => {
                    index += 1;
                    options.engine_packages = args
                        .get(index)
                        .ok_or_else(|| "--engine-packages requires a value".to_string())?
                        .clone();
                }
                value if value.starts_with("--engine-packages=") => {
                    options.engine_packages = value["--engine-packages=".len()..].to_string();
                }
                other => return Err(format!("unknown build-bundle option '{other}'")),
            }
            index += 1;
        }
        Ok(options)
    }
}

fn print_build_bundle_help() {
    println!("Usage: acacia-dev build-bundle [options]");
    println!();
    println!("Builds Acacia desktop or headless CLI bundles.");
    println!(
        "desktop: launcher + editor + CLI for Fedora, Ubuntu, SteamOS, or Apple Silicon macOS."
    );
    println!("headless: build-only CLI staged at target/dev-bundle/acacia-headless.");
    println!("desktop macOS stages target/dev-app/acacia.app. Desktop Linux stages target/dev-bundle/acacia.");
    println!();
    println!("Options:");
    println!("  --clean                         Clean bundle build artifacts before building.");
    println!("  --release                       Build release artifacts.");
    println!("  --bundle-profile <profile>      desktop (default) or headless.");
    println!("  --engine-packages <selection>   Editor package profile or comma-separated package ids. Defaults to full.");
    println!("  -h, --help                      Show this help.");
}

struct BundleEditorPlan {
    manifest_path: PathBuf,
    managed_defines: String,
    cargo_features: Vec<String>,
}

fn prepare_bundle_editor_plan(
    root: &Path,
    profile: &str,
    engine_packages: &str,
) -> Result<BundleEditorPlan, String> {
    let plan_dir = root.join("target/editor-build-plan").join(profile);
    let manifest_path = plan_dir.join("editor-package-build.json");
    let plan = resolve_editor_build_plan(&editor_build_profile_root(root), engine_packages)?;
    let manifest_text = serde_json::to_string_pretty(&plan.manifest)
        .map_err(|err| format!("serialize editor package build manifest: {err}"))?;
    write_text_file(&manifest_path, &manifest_text)?;
    Ok(BundleEditorPlan {
        manifest_path,
        managed_defines: managed_engine_package_defines(&plan.packages),
        cargo_features: editor_cargo_features_for_packages(&plan.packages),
    })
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

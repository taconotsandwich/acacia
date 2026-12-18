use std::path::PathBuf;

use acacia_engine_packages::{
    CargoFeatureContext, cargo_features_for_packages, editor_build_profile_root, editor_cargo_features_for_packages,
    feature_sync::{engine_package_contract_report, resolve_editor_build_plan},
    managed_engine_package_defines,
};
use serde_json::json;

use acacia_dev_support::{DEFAULT_ENGINE_PROFILE, workspace_root};

pub(crate) fn engine_package_report(args: Vec<String>) -> Result<(), String> {
    let clap_args = acacia_dev_support::prepare_clap_args(&args, &[]);
    let options: EnginePackageReportOptions =
        acacia_dev_support::parse_clap("packages", &clap_args).map_err(|error| error.to_string())?;
    if options.help {
        println!("Usage: just packages [options]");
        println!("       just packages sync [--write] [--json]");
        println!("       just packages plan [options]");
        println!("       just packages managed");
        println!();
        println!("Default: check engine package compile contracts.");
        println!("sync checks generated Cargo features; --write updates them.");
        println!("plan prints an engine profile's editor build plan as JSON; defaults to {DEFAULT_ENGINE_PROFILE}.");
        println!("managed checks source reference availability for every valid package selection.");
        println!();
        println!("  --json      output machine-readable report");
        println!("  -h, --help  show this help");
        return Ok(());
    }
    let root = workspace_root().map_err(|error| error.to_string())?;
    let reports = engine_package_contract_report(&root).map_err(|error| error.to_string())?;
    let ok = reports.iter().all(|report| report.mismatches.is_empty());

    if options.json {
        println!(
            "{}",
            json!({
                "ok": ok,
                "contexts": reports.iter().map(|report| {
                    json!({
                        "name": report.name,
                        "manifest": report.manifest.display().to_string(),
                        "mismatches": report.mismatches,
                    })
                }).collect::<Vec<_>>()
            })
        );
    } else {
        println!(
            "engine package compile contract: {}",
            if ok { "ok" } else { "mismatch" }
        );
        for report in &reports {
            if report.mismatches.is_empty() {
                println!("  {}: ok", report.name);
            } else {
                println!("  {}:", report.name);
                for mismatch in &report.mismatches {
                    println!("    - {mismatch}");
                }
            }
        }
    }

    if ok {
        Ok(())
    } else {
        Err("engine package compile contract mismatch".to_string())
    }
}

#[derive(Debug, clap::Parser)]
#[command(
    disable_help_flag = true,
    disable_version_flag = true,
    args_override_self = true,
    color = clap::ColorChoice::Never
)]
struct EnginePackageReportOptions {
    #[arg(long)]
    json: bool,
    #[arg(long)]
    help: bool,
}

pub(crate) fn engine_package_sync(args: Vec<String>) -> Result<(), String> {
    let options = EnginePackageSyncOptions::parse(args)?;
    if options.help {
        print_engine_package_sync_help();
        return Ok(());
    }

    let root = workspace_root().map_err(|error| error.to_string())?;
    let reports = acacia_engine_packages::feature_sync::engine_package_sync_reports(&root, options.write)
        .map_err(|error| error.to_string())?;
    let ok = reports.iter().all(|report| report.mismatches.is_empty());

    if options.json {
        println!(
            "{}",
            json!({
                "ok": ok,
                "mode": if options.write { "write" } else { "check" },
                "contexts": reports.iter().map(|report| {
                    json!({
                        "name": report.name,
                        "manifest": report.manifest.display().to_string(),
                        "updated": report.updated,
                        "mismatches": report.mismatches,
                    })
                }).collect::<Vec<_>>(),
            })
        );
    } else {
        println!("engine package feature sync: {}", if ok { "ok" } else { "drift" });
        for report in &reports {
            let action = if report.updated { "updated" } else { "checked" };
            if report.mismatches.is_empty() {
                println!("  {}: {action}", report.name);
            } else {
                println!("  {}:", report.name);
                for mismatch in &report.mismatches {
                    println!("    - {mismatch}");
                }
            }
        }
    }

    if ok {
        Ok(())
    } else if options.write {
        Err("engine package feature sync wrote changes but drift remains".to_string())
    } else {
        Err("engine package feature drift detected; run just packages sync --write".to_string())
    }
}

fn print_engine_package_sync_help() {
    println!("just packages sync");
    println!();
    println!("  --check  verify generated Cargo features and managed source rules; default");
    println!("  --write  rewrite generated Cargo features and managed source rules from the catalog");
    println!("  --json   output machine-readable report");
    println!("  --help   show this help");
}

#[derive(Clone, Debug, Default, Eq, PartialEq, clap::Parser)]
#[command(
    disable_help_flag = true,
    disable_version_flag = true,
    args_override_self = true,
    color = clap::ColorChoice::Never
)]
pub(crate) struct EnginePackageSyncOptions {
    #[arg(long, overrides_with = "write")]
    check: bool,
    #[arg(long, overrides_with = "check")]
    pub(crate) write: bool,
    #[arg(long)]
    pub(crate) json: bool,
    #[arg(long)]
    pub(crate) help: bool,
}

impl EnginePackageSyncOptions {
    pub(crate) fn parse(args: Vec<String>) -> Result<Self, String> {
        let clap_args = acacia_dev_support::prepare_clap_args(&args, &[]);
        let mut options =
            acacia_dev_support::parse_clap::<Self>("packages sync", &clap_args).map_err(|error| error.to_string())?;
        options.write &= !options.check;
        Ok(options)
    }
}

pub(crate) fn editor_build_plan(args: Vec<String>) -> Result<(), String> {
    let options = EditorBuildPlanOptions::parse(args)?;
    if options.help {
        print_editor_build_plan_help();
        return Ok(());
    }

    let root = workspace_root().map_err(|error| error.to_string())?;
    let profile_root = editor_build_profile_root(&root);
    let plan = resolve_editor_build_plan(&profile_root, &options.engine_profile).map_err(|error| error.to_string())?;
    let cargo_features = editor_cargo_features_for_packages(&plan.packages);
    let editor_cli_cargo_features = cargo_features_for_packages(CargoFeatureContext::EditorCli, &plan.packages);
    let play_child_cargo_features = cargo_features_for_packages(CargoFeatureContext::PlayChild, &plan.packages);
    let cli_cargo_features = cargo_features_for_packages(CargoFeatureContext::Cli, &plan.packages);
    let import_cargo_features = cargo_features_for_packages(CargoFeatureContext::Import, &plan.packages);
    let runtime_cargo_features = cargo_features_for_packages(CargoFeatureContext::Runtime, &plan.packages);
    if let Some(path) = &options.manifest_out {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| format!("create {}: {err}", parent.display()))?;
        }
        let text = serde_json::to_string_pretty(&plan.manifest)
            .map_err(|err| format!("serialize editor package build manifest: {err}"))?;
        std::fs::write(path, text).map_err(|err| format!("write {}: {err}", path.display()))?;
    }

    match options.format {
        EditorBuildPlanFormat::Json => {
            println!(
                "{}",
                json!({
                    "source": plan.source,
                    "mode": plan.mode,
                    "profileName": plan.profile_name,
                    "bundleArtifacts": plan.bundle_artifacts.iter().map(|artifact| artifact.as_str()).collect::<Vec<_>>(),
                    "manifestPath": options.manifest_out.as_ref().map(|path| path.display().to_string()),
                    "requested": plan.packages.requested(),
                    "enabled": plan.packages.enabled(),
                    "managedDefines": managed_engine_package_defines(&plan.packages),
                    "cargoFeatures": cargo_features,
                    "editorCliCargoFeatures": editor_cli_cargo_features,
                    "playChildCargoFeatures": play_child_cargo_features,
                    "cliCargoFeatures": cli_cargo_features,
                    "importCargoFeatures": import_cargo_features,
                    "runtimeCargoFeatures": runtime_cargo_features,
                    "manifest": plan.manifest,
                })
            );
        }
        EditorBuildPlanFormat::Shell => {
            println!("source={}", shell_quote(&plan.source));
            println!("mode={}", shell_quote(&plan.mode));
            println!(
                "profile_name={}",
                shell_quote(plan.profile_name.as_deref().unwrap_or_default())
            );
            println!(
                "bundle_artifacts={}",
                shell_quote(
                    &plan
                        .bundle_artifacts
                        .iter()
                        .map(|artifact| artifact.as_str())
                        .collect::<Vec<_>>()
                        .join(",")
                )
            );
            println!(
                "manifest_path={}",
                shell_quote(
                    &options
                        .manifest_out
                        .as_ref()
                        .map(|path| path.display().to_string())
                        .unwrap_or_default()
                )
            );
            println!(
                "managed_defines={}",
                shell_quote(&managed_engine_package_defines(&plan.packages))
            );
            println!("requested={}", shell_quote(&plan.packages.requested().join(",")));
            println!("enabled={}", shell_quote(&plan.packages.enabled().join(",")));
            println!("cargo_features={}", shell_quote(&cargo_features.join(",")));
            println!(
                "editor_cli_cargo_features={}",
                shell_quote(&editor_cli_cargo_features.join(","))
            );
            println!(
                "play_child_cargo_features={}",
                shell_quote(&play_child_cargo_features.join(","))
            );
            println!("cli_cargo_features={}", shell_quote(&cli_cargo_features.join(",")));
            println!(
                "import_cargo_features={}",
                shell_quote(&import_cargo_features.join(","))
            );
            println!(
                "runtime_cargo_features={}",
                shell_quote(&runtime_cargo_features.join(","))
            );
        }
    }
    Ok(())
}

pub(crate) fn shell_quote(value: &str) -> String {
    if !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_-.,/:=@".contains(&byte))
    {
        value.to_string()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

fn print_editor_build_plan_help() {
    println!("Usage: just packages plan [options]");
    println!();
    println!("Default: the {DEFAULT_ENGINE_PROFILE} engine profile, JSON output.");
    println!();
    println!("  --engine-profile <profile|path>           bundled profile id, package list or TOML profile path");
    println!("  --manifest-out <path>                     write editor-package-build.json");
    println!("  --format json|shell                       output format; defaults to json");
    println!("  --help                                    show this help");
}

const EDITOR_BUILD_PLAN_VALUE_OPTIONS: &[&str] = &["--engine-profile", "--manifest-out", "--format"];

#[derive(Clone, Debug, Eq, PartialEq, clap::Parser)]
#[command(
    disable_help_flag = true,
    disable_version_flag = true,
    args_override_self = true,
    color = clap::ColorChoice::Never
)]
pub(crate) struct EditorBuildPlanOptions {
    #[arg(long, default_value = DEFAULT_ENGINE_PROFILE, value_parser = parse_engine_profile)]
    pub(crate) engine_profile: String,
    #[arg(long, value_parser = parse_manifest_out)]
    pub(crate) manifest_out: Option<PathBuf>,
    #[arg(long, value_enum, default_value = "json")]
    pub(crate) format: EditorBuildPlanFormat,
    #[arg(long)]
    pub(crate) help: bool,
}

impl EditorBuildPlanOptions {
    pub(crate) fn parse(args: Vec<String>) -> Result<Self, String> {
        let clap_args = acacia_dev_support::prepare_clap_args(&args, EDITOR_BUILD_PLAN_VALUE_OPTIONS);
        acacia_dev_support::parse_clap("packages plan", &clap_args).map_err(|error| error.to_string())
    }
}

fn parse_engine_profile(value: &str) -> Result<String, String> {
    non_empty_arg("--engine-profile", value)
}

fn parse_manifest_out(value: &str) -> Result<PathBuf, String> {
    non_empty_arg("--manifest-out", value).map(PathBuf::from)
}

fn non_empty_arg(name: &str, value: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() {
        Err(format!("{name} requires a non-empty value"))
    } else {
        Ok(value.to_string())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, clap::ValueEnum)]
pub(crate) enum EditorBuildPlanFormat {
    Json,
    Shell,
}

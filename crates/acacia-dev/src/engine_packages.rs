use std::path::PathBuf;

use acacia_engine_packages::{
    editor_build_profile_root, editor_cargo_features_for_packages,
    feature_sync::{engine_package_contract_report, resolve_editor_build_plan},
    managed_engine_package_defines,
};
use serde_json::json;

use super::workspace_root;

pub(crate) fn engine_package_report(args: Vec<String>) -> Result<(), String> {
    let Some(json) = parse_json_only_command("engine-package-report", args)? else {
        return Ok(());
    };
    let root = workspace_root()?;
    let reports = engine_package_contract_report(&root)?;
    let ok = reports.iter().all(|report| report.mismatches.is_empty());

    if json {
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

fn parse_json_only_command(name: &str, args: Vec<String>) -> Result<Option<bool>, String> {
    let mut json = false;
    for arg in args {
        match arg.as_str() {
            "--json" => json = true,
            "help" | "-h" | "--help" => {
                println!("just {name}");
                println!();
                println!("  --json  output machine-readable report");
                return Ok(None);
            }
            other => return Err(format!("unknown {name} option '{other}'")),
        }
    }
    Ok(Some(json))
}

pub(crate) fn engine_package_sync(args: Vec<String>) -> Result<(), String> {
    let options = EnginePackageSyncOptions::parse(args)?;
    if options.help {
        print_engine_package_sync_help();
        return Ok(());
    }

    let root = workspace_root()?;
    let reports =
        acacia_engine_packages::feature_sync::engine_package_sync_reports(&root, options.write)?;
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
        println!(
            "engine package feature sync: {}",
            if ok { "ok" } else { "drift" }
        );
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
        Err("engine package feature drift detected; run just engine-package-sync-write".to_string())
    }
}

fn print_engine_package_sync_help() {
    println!("just engine-package-sync");
    println!();
    println!("  --check  verify managed Cargo feature arrays; default");
    println!("  --write  rewrite managed Cargo feature arrays from the package catalog");
    println!("  --json   output machine-readable report");
    println!("  --help   show this help");
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct EnginePackageSyncOptions {
    pub(crate) write: bool,
    pub(crate) json: bool,
    pub(crate) help: bool,
}

impl EnginePackageSyncOptions {
    pub(crate) fn parse(args: Vec<String>) -> Result<Self, String> {
        let mut options = Self::default();
        for arg in args {
            match arg.as_str() {
                "--check" => options.write = false,
                "--write" => options.write = true,
                "--json" => options.json = true,
                "help" | "-h" | "--help" => options.help = true,
                other => return Err(format!("unknown engine-package-sync option '{other}'")),
            }
        }
        Ok(options)
    }
}

pub(crate) fn editor_build_plan(args: Vec<String>) -> Result<(), String> {
    let options = EditorBuildPlanOptions::parse(args)?;
    if options.help {
        print_editor_build_plan_help();
        return Ok(());
    }

    let root = workspace_root()?;
    let profile_root = editor_build_profile_root(&root);
    let plan = resolve_editor_build_plan(&profile_root, &options.engine_profile)?;
    let cargo_features = editor_cargo_features_for_packages(&plan.packages);
    if let Some(path) = &options.manifest_out {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| format!("create {}: {err}", parent.display()))?;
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
                    "manifest": plan.manifest,
                })
            );
        }
        EditorBuildPlanFormat::Shell => {
            println!("source={}", plan.source);
            println!("mode={}", plan.mode);
            println!("profile_name={}", plan.profile_name.unwrap_or_default());
            println!(
                "bundle_artifacts={}",
                plan.bundle_artifacts
                    .iter()
                    .map(|artifact| artifact.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            );
            println!(
                "manifest_path={}",
                options
                    .manifest_out
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_default()
            );
            println!(
                "managed_defines={}",
                managed_engine_package_defines(&plan.packages)
            );
            println!("requested={}", plan.packages.requested().join(","));
            println!("enabled={}", plan.packages.enabled().join(","));
            println!("cargo_features={}", cargo_features.join(","));
        }
    }
    Ok(())
}

fn print_editor_build_plan_help() {
    println!("just editor-build-plan");
    println!();
    println!("  --engine-profile <profile|path>           bundled profile id or TOML profile path");
    println!("  --manifest-out <path>                     write editor-package-build.json");
    println!("  --format json|shell                       output format; defaults to json");
    println!("  --json                                    alias for --format json");
    println!("  --shell                                   alias for --format shell");
    println!("  --help                                    show this help");
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct EditorBuildPlanOptions {
    pub(crate) engine_profile: String,
    pub(crate) manifest_out: Option<PathBuf>,
    pub(crate) format: EditorBuildPlanFormat,
    pub(crate) help: bool,
}

impl EditorBuildPlanOptions {
    pub(crate) fn parse(args: Vec<String>) -> Result<Self, String> {
        let mut options = Self {
            engine_profile: "full".to_string(),
            manifest_out: None,
            format: EditorBuildPlanFormat::Json,
            help: false,
        };
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            if let Some(value) = arg.strip_prefix("--engine-profile=") {
                options.engine_profile = non_empty_arg("--engine-profile", value)?;
            } else if arg == "--engine-profile" {
                let value = args
                    .next()
                    .ok_or_else(|| "--engine-profile requires a value".to_string())?;
                options.engine_profile = non_empty_arg("--engine-profile", &value)?;
            } else if let Some(value) = arg.strip_prefix("--manifest-out=") {
                options.manifest_out = Some(PathBuf::from(non_empty_arg("--manifest-out", value)?));
            } else if arg == "--manifest-out" {
                let value = args
                    .next()
                    .ok_or_else(|| "--manifest-out requires a value".to_string())?;
                options.manifest_out =
                    Some(PathBuf::from(non_empty_arg("--manifest-out", &value)?));
            } else if let Some(value) = arg.strip_prefix("--format=") {
                options.format = EditorBuildPlanFormat::parse(value)?;
            } else if arg == "--format" {
                let value = args
                    .next()
                    .ok_or_else(|| "--format requires a value".to_string())?;
                options.format = EditorBuildPlanFormat::parse(&value)?;
            } else if arg == "--json" {
                options.format = EditorBuildPlanFormat::Json;
            } else if arg == "--shell" {
                options.format = EditorBuildPlanFormat::Shell;
            } else if matches!(arg.as_str(), "help" | "-h" | "--help") {
                options.help = true;
            } else {
                return Err(format!("unknown editor-build-plan option '{arg}'"));
            }
        }
        Ok(options)
    }
}

fn non_empty_arg(name: &str, value: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() {
        Err(format!("{name} requires a non-empty value"))
    } else {
        Ok(value.to_string())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EditorBuildPlanFormat {
    Json,
    Shell,
}

impl EditorBuildPlanFormat {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "json" => Ok(Self::Json),
            "shell" => Ok(Self::Shell),
            other => Err(format!("unknown editor-build-plan format '{other}'")),
        }
    }
}

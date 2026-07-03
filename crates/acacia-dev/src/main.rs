use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};
#[cfg(test)]
use std::{
    ffi::OsStr,
    process::Stdio,
    time::{Duration, Instant},
};

mod actions;
mod coverage;
mod engine_packages;
mod process_helpers;
mod ui_session;
mod verify;

#[cfg(test)]
use self::actions::{
    action_coverage, ActionSpec, CaseKind, CoverageStatus, ACTIONS, TIERS_BUILD_MATRIX,
    TIERS_DEVICE_SMOKE, TIERS_DOGFOOD, TIERS_DOGFOOD_RUNTIME, TIERS_GPU_RUNTIME, TIERS_RELEASE,
    TIERS_TILEMAP, TIERS_UI_MAC, UNMAPPED_COVERAGE_DETAIL,
};
use self::actions::{actions_json, print_actions};
use self::engine_packages::{editor_build_plan, engine_package_report, engine_package_sync};
#[cfg(test)]
use self::engine_packages::{
    EditorBuildPlanFormat, EditorBuildPlanOptions, EnginePackageSyncOptions,
};
use self::process_helpers::exit_status_label;
#[cfg(test)]
use self::ui_session::{
    linux_kde_session_unavailable, linux_kde_session_unavailable_from,
    macos_gui_session_unavailable, macos_gui_session_unavailable_from,
};
#[cfg(test)]
use self::verify::*;
#[cfg(test)]
use acacia_engine_packages::{editor_build_profile_root, editor_cargo_features_for_packages};
#[cfg(test)]
use wait_timeout::ChildExt;

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("acacia-dev: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(mut args: Vec<String>) -> Result<(), String> {
    let Some(command) = args.first().cloned() else {
        print_help();
        return Ok(());
    };
    args.remove(0);

    match command.as_str() {
        "actions" => actions(args),
        "build-bundle" => build_bundle(args),
        "check-bindgen" => check_bindgen(),
        "coverage" => coverage::coverage(args),
        "editor-build-plan" => editor_build_plan(args),
        "engine-package-report" => engine_package_report(args),
        "engine-package-sync" => engine_package_sync(args),
        "verify" => verify::verify(args),
        "help" | "-h" | "--help" => {
            print_help();
            Ok(())
        }
        other => Err(format!("unknown command '{other}'")),
    }
}

fn build_bundle(args: Vec<String>) -> Result<(), String> {
    acacia_dev_bundle::cmd_build_bundle(args)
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

fn require_tool_in_path(tool: &str) -> Result<(), String> {
    let paths = env::var_os("PATH").ok_or_else(|| "PATH is not set".to_string())?;
    if env::split_paths(&paths).any(|path| path.join(tool).is_file()) {
        return Ok(());
    }
    Err(format!("{tool} is required"))
}

fn run_status(root: &Path, program: &str, args: &[String]) -> Result<(), String> {
    let status = Command::new(program)
        .current_dir(root)
        .args(args)
        .status()
        .map_err(|err| format!("failed to start {program}: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "{program} {} failed with {}",
            args.join(" "),
            exit_status_label(status)
        ))
    }
}

fn print_help() {
    println!("acacia-dev");
    println!();
    println!("  acacia-dev actions [--coverage|--json]");
    println!("  acacia-dev build-bundle [--bundle-profile desktop|headless] [--clean] [--release] [--engine-packages <profile|package-list>]");
    println!("  acacia-dev check-bindgen");
    println!("  acacia-dev coverage [--rust-only|--dotnet-only] [--html] [--open]");
    println!("  acacia-dev editor-build-plan [--engine-packages <profile|package-list>] [--manifest-out <path>] [--format json|shell]");
    println!("  acacia-dev engine-package-report [--json]");
    println!("  acacia-dev engine-package-sync [--check|--write|--json]");
    println!("  acacia-dev verify [fast|editor|replay|ui-doc|input|viewport|tilemap|coreclr|gpu|gpu-runtime|gpu-readback|gpu-shell|ui-linux|ui-mac|dogfood|dogfood-runtime|release|build-matrix|device-smoke|mac|linux|android|all-available|all-strict|all] [--list|--dry-run|--keep-going|--json|--only <text>|--skip <text>|--timeout <seconds>|--log-dir <path>|--actions]");
}

fn check_bindgen() -> Result<(), String> {
    let root = workspace_root()?;
    let generated_root = root
        .join("target")
        .join("acacia-dev")
        .join(format!("bindgen-check-{}", std::process::id()));
    let rust_out = generated_root.join("bindings/output");
    let csharp_out = generated_root.join("dotnet/Acacia/Engine");
    let header_out = rust_out.join("acacia.h");
    let _ = std::fs::remove_dir_all(&generated_root);
    std::fs::create_dir_all(&rust_out)
        .map_err(|err| format!("create {}: {err}", rust_out.display()))?;
    std::fs::create_dir_all(&csharp_out)
        .map_err(|err| format!("create {}: {err}", csharp_out.display()))?;

    let status = Command::new("cargo")
        .current_dir(&root)
        .arg("run")
        .arg("-p")
        .arg("acacia-bindgen")
        .arg("--")
        .arg("--api-dir")
        .arg("crates/acacia-bindgen/api")
        .arg("--rust-out")
        .arg(&rust_out)
        .arg("--csharp-out")
        .arg(&csharp_out)
        .arg("--header-out")
        .arg(&header_out)
        .status()
        .map_err(|err| format!("run acacia-bindgen: {err}"))?;
    if !status.success() {
        let _ = std::fs::remove_dir_all(&generated_root);
        return Err(format!("acacia-bindgen failed with {status}"));
    }

    let mut drift = Vec::new();
    for name in [
        "layout_assertions.rs",
        "ffi_types.rs",
        "layout_hashes.rs",
        "managed_component_kinds.rs",
        "ffi_retain.rs",
        "acacia.h",
    ] {
        compare_generated_file(
            &root.join("bindings/output").join(name),
            &rust_out.join(name),
            &mut drift,
        )?;
    }
    for name in [
        "FfiTypes.g.cs",
        "NativeMethods.g.cs",
        "ManagedComponentKinds.g.cs",
    ] {
        compare_generated_file(
            &root.join("dotnet/Acacia/Engine").join(name),
            &csharp_out.join(name),
            &mut drift,
        )?;
    }
    let _ = std::fs::remove_dir_all(&generated_root);

    if drift.is_empty() {
        println!("generated bindings are current");
        Ok(())
    } else {
        Err(format!(
            "generated binding drift detected: {}",
            drift
                .iter()
                .map(|path: &PathBuf| path.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ))
    }
}

fn compare_generated_file(
    committed: &Path,
    generated: &Path,
    drift: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let committed_text = std::fs::read_to_string(committed)
        .map_err(|err| format!("read {}: {err}", committed.display()))?;
    let generated_text = std::fs::read_to_string(generated)
        .map_err(|err| format!("read {}: {err}", generated.display()))?;
    if committed_text != generated_text {
        drift.push(committed.to_path_buf());
    }
    Ok(())
}

fn actions(args: Vec<String>) -> Result<(), String> {
    let options = ActionOptions::parse(args)?;
    if options.help {
        print_actions_help();
    } else if options.json {
        println!("{}", actions_json());
    } else {
        print_actions(options.coverage);
    }
    Ok(())
}

fn print_actions_help() {
    println!("acacia-dev actions");
    println!();
    println!("  --coverage  include runnable/deferred/not-implemented coverage metadata");
    println!("  --json      emit machine-readable action inventory with coverage metadata");
    println!("  --help      show this help");
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct ActionOptions {
    coverage: bool,
    json: bool,
    help: bool,
}

impl ActionOptions {
    fn parse(args: Vec<String>) -> Result<Self, String> {
        let mut options = Self::default();
        for arg in args {
            match arg.as_str() {
                "--coverage" => options.coverage = true,
                "--json" => options.json = true,
                "help" | "-h" | "--help" => options.help = true,
                other => return Err(format!("unknown actions option '{other}'")),
            }
        }
        Ok(options)
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

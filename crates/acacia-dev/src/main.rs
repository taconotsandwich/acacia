use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
};
#[cfg(test)]
use std::{
    ffi::OsStr,
    time::{Duration, Instant},
};

mod acceptance_artifacts;
mod acceptance_catalog;
mod actions;
mod bench;
mod complexity;
mod coverage;
mod deny;
#[cfg(test)]
#[path = "tests/dependency_contract/mod.rs"]
mod dependency_contract;
mod engine_packages;
mod formal;
mod git_source_files;
mod import_artifacts;
mod inspect;
mod line_cap;
mod machete;
mod managed_artifacts;
mod miri;
mod mutants;
mod nativeaot_link;
mod nostd_host_probe;
mod process_helpers;
#[cfg(test)]
#[path = "tests/source_text_ratchet/mod.rs"]
mod source_text_ratchet;
mod test_artifacts;
mod toolchain;
mod ui_session;
mod unsafe_budget;
mod verify;
mod warnings;

#[cfg(test)]
use self::actions::{action_coverage, ActionSpec, CaseKind, ACTIONS};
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
use acacia_engine_packages::{
    editor_build_profile_root, editor_cargo_features_for_packages, BundleArtifact,
};
#[cfg(test)]
use acacia_validation::ActionDisposition;
#[cfg(test)]
use wait_timeout::ChildExt;

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("just task: {message}");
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
        "acceptance-test-worker" => acceptance_artifacts::stage_test_worker(args),
        "acceptance-wasm-bindgen" => acceptance_artifacts::stage_wasm_bindgen(args),
        "acceptance-catalog" => acceptance_catalog::qualify(args),
        "build-import-fixture" => import_artifacts::provision_build_import_fixture(args),
        "bundle" => acacia_dev_bundle::cmd_bundle(args),
        "bench" => bench::bench(args),
        "bench-check" => bench::check(args),
        "bench-list" => bench::list(args),
        "check" => verify::check(args),
        "check-bindgen" => check_bindgen(),
        "complexity" => complexity::complexity(args),
        "coreclr-import-fixture" => import_artifacts::provision_coreclr_import_fixture(args),
        "coverage" => coverage::coverage(args),
        "deny" => deny::deny(args),
        "editor-build-plan" => editor_build_plan(args),
        "engine-package-report" => engine_package_report(args),
        "engine-package-sync" => engine_package_sync(args),
        "formal-materialize" => formal::materialize(args),
        "inspect" => inspect::inspect(
            args,
            acacia_project::manifest::GraphicsSoftwareAdapterPolicy::Forbid,
            None,
        ),
        "_inspect-one" => inspect::inspect_one(args),
        "line-cap" => line_cap::line_cap(args),
        "machete" => machete::machete(args),
        "managed-native-ffi" => managed_artifacts::stage_managed_native_ffi(args),
        "miri" => miri::miri(args),
        "mutants" => mutants::mutants(args),
        "nativeaot-link" => nativeaot_link::nativeaot_link(args),
        "nostd-host-probe" => nostd_host_probe::nostd_host_probe(args),
        "plan" => verify::plan(args),
        "tiers" => verify::tiers(args),
        "toolchain-check" => toolchain::check(args),
        "unsafe-budget" => unsafe_budget::unsafe_budget(args),
        "warnings" => warnings::warnings(args),
        "help" | "-h" | "--help" => {
            print_help();
            Ok(())
        }
        other => Err(format!("unknown command '{other}'")),
    }
}

fn prepare_help_alias_args(
    command: &str,
    args: &[String],
    value_options: &[&str],
) -> Result<Vec<String>, String> {
    let mut args_to_check = args.iter();
    while let Some(arg) = args_to_check.next() {
        if value_options.contains(&arg.as_str()) {
            args_to_check.next();
        } else if arg == "--" {
            return Err(format!("unknown {command} option '--'"));
        }
    }
    Ok(acacia_dev_bundle::prepare_clap_args(args, value_options)
        .into_iter()
        .map(|arg| {
            if arg == "help" {
                "--help".to_string()
            } else {
                arg
            }
        })
        .collect())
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
    // `find_executable` reports a missing tool and an unset `PATH` the same
    // way, so the environment is checked first to keep the two messages apart.
    if env::var_os("PATH").is_none() {
        return Err("PATH is not set".to_string());
    }
    if acacia_fs::find_executable(tool).is_some() {
        return Ok(());
    }
    Err(format!("{tool} is required"))
}

fn require_cargo_subcommand(subcommand: &str, install_hint: &str) -> Result<(), String> {
    let unavailable = cargo_subcommand_unavailable_message(subcommand, install_hint);
    let status = cargo_subcommand_command(subcommand)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|err| format!("{unavailable}; failed to start cargo: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(unavailable)
    }
}

fn cargo_subcommand_command(subcommand: &str) -> Command {
    let mut command = Command::new("cargo");
    command.env_remove("CARGO_PKG_NAME").arg(subcommand);
    command
}

fn cargo_subcommand_unavailable_message(subcommand: &str, install_hint: &str) -> String {
    format!("cargo {subcommand} is required; install it with `{install_hint}`")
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
    println!("acacia-dev is an internal implementation binary.");
    println!();
    println!("Use Just from the workspace root:");
    println!();
    println!("  just --list");
}

fn check_bindgen() -> Result<(), String> {
    let root = workspace_root()?;
    let generated_root = root
        .join("target")
        .join("acacia-dev")
        .join(format!("bindgen-check-{}", std::process::id()));
    let rust_out = generated_root.join("bindings/output");
    let csharp_out = generated_root.join("dotnet/Acacia/Engine");
    let timeline_out = csharp_out.join("Timeline/Generated");
    let editor_routes_out = generated_root.join("dotnet/Acacia/Editor/EditorRoutes.g.cs");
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
        .arg("--api-root")
        .arg(".")
        .arg("--rust-out")
        .arg(&rust_out)
        .arg("--csharp-out")
        .arg(&csharp_out)
        .arg("--header-out")
        .arg(&header_out)
        .arg("--editor-routes-out")
        .arg(&editor_routes_out)
        .arg("--timeline-input")
        .arg("crates/acacia-bindgen/api/timeline/timeline.toml")
        .arg("--timeline-out")
        .arg(&timeline_out)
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
    let committed_csharp = root.join("dotnet/Acacia/Engine");
    drift.extend(generated_csharp_drift(&committed_csharp, &csharp_out)?);
    compare_generated_file(
        &root.join("dotnet/Acacia/Editor/EditorRoutes.g.cs"),
        &editor_routes_out,
        &mut drift,
    )?;
    let _ = std::fs::remove_dir_all(&generated_root);

    if drift.is_empty() {
        println!("generated bindings are current");
        Ok(())
    } else {
        Err(format!(
            "generated binding drift detected: {}",
            drift.join(", ")
        ))
    }
}

fn generated_csharp_drift(
    committed_dir: &Path,
    generated_dir: &Path,
) -> Result<Vec<String>, String> {
    let mut drift = Vec::new();
    let generated_names = generated_csharp_files(generated_dir)?;
    for name in &generated_names {
        compare_generated_file(
            &committed_dir.join(name),
            &generated_dir.join(name),
            &mut drift,
        )?;
    }
    for name in generated_csharp_files(committed_dir)? {
        if !generated_names.contains(&name) {
            drift.push(format!(
                "{} (not emitted by acacia-bindgen)",
                committed_dir.join(name).display()
            ));
        }
    }
    Ok(drift)
}

fn generated_csharp_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    collect_generated_csharp_files(dir, Path::new(""), &mut files)?;
    files.sort();
    Ok(files)
}

fn collect_generated_csharp_files(
    dir: &Path,
    prefix: &Path,
    files: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let entries =
        std::fs::read_dir(dir).map_err(|err| format!("read dir {}: {err}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|err| format!("read dir {}: {err}", dir.display()))?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let path = entry.path();
        if entry
            .file_type()
            .map_err(|err| format!("read dir {}: {err}", dir.display()))?
            .is_dir()
        {
            if name == "bin" || name == "obj" {
                continue;
            }
            collect_generated_csharp_files(&path, &prefix.join(name), files)?;
        } else if name.ends_with(".g.cs") {
            files.push(prefix.join(name));
        }
    }
    Ok(())
}

fn compare_generated_file(
    committed: &Path,
    generated: &Path,
    drift: &mut Vec<String>,
) -> Result<(), String> {
    let generated_text = std::fs::read_to_string(generated)
        .map_err(|err| format!("read {}: {err}", generated.display()))?;
    let Ok(committed_text) = std::fs::read_to_string(committed) else {
        drift.push(format!("{} (missing)", committed.display()));
        return Ok(());
    };
    if committed_text != generated_text {
        drift.push(format!("{} (content differs)", committed.display()));
    }
    Ok(())
}

fn actions(args: Vec<String>) -> Result<(), String> {
    let options = ActionOptions::parse(args)?;
    if options.help {
        print_actions_help();
    } else if options.json {
        println!("{}", actions_json()?);
    } else {
        print_actions(options.coverage)?;
    }
    Ok(())
}

fn print_actions_help() {
    println!("just actions");
    println!();
    println!("  --coverage  include runnable/deferred/not-implemented coverage metadata");
    println!("  --json      emit machine-readable action inventory with coverage metadata");
    println!("  --help      show this help");
}

#[derive(Clone, Debug, Default, Eq, PartialEq, clap::Parser)]
#[command(
    disable_help_flag = true,
    disable_version_flag = true,
    args_override_self = true,
    color = clap::ColorChoice::Never
)]
struct ActionOptions {
    #[arg(long)]
    coverage: bool,
    #[arg(long)]
    json: bool,
    #[arg(long)]
    help: bool,
}

impl ActionOptions {
    fn parse(args: Vec<String>) -> Result<Self, String> {
        let clap_args = prepare_help_alias_args("actions", &args, &[])?;
        acacia_dev_bundle::parse_clap("actions", &clap_args)
    }
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

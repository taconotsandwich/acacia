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

mod acceptance_artifacts;
mod acceptance_catalog;
mod acceptance_partition;
mod actions;
mod bench;
mod cargo_hack;
mod cargo_inventory;
mod cargo_selection;
mod cargo_target;
mod complexity;
mod copyleft;
#[cfg(test)]
#[path = "tests/dependency_contract/mod.rs"]
mod dependency_contract;
mod dev_tools;
mod dotnet_trx;
mod engine_packages;
mod external_texture;
mod fixtures;
mod formal;
mod git_source_files;
mod import_artifacts;
mod inspect;
mod kani;
mod line_cap;
mod managed_artifacts;
mod managed_contract;
mod miri;
mod mutants;
mod nativeaot_link;
mod nostd_host_probe;
mod probe;
mod process;
mod process_helpers;
mod rows;
mod serve_web;
#[cfg(test)]
#[path = "tests/source_text_ratchet/mod.rs"]
mod source_text_ratchet;
mod step_catalog;
mod target_device_artifacts;
mod tasks;
mod test_artifacts;
mod toolchain;
mod ui_session;
mod unsafe_budget;
mod verify;
#[cfg(test)]
#[path = "tests/warnings/mod.rs"]
mod warnings;
mod workspace_artifacts;

#[cfg(test)]
use self::actions::{action_coverage, ActionSpec, CaseKind, ACTIONS};
use self::actions::{actions_json, print_actions};
#[cfg(test)]
use self::cargo_target::{current_host_triple, CargoTestTarget};
use self::engine_packages::{editor_build_plan, engine_package_report, engine_package_sync};
#[cfg(test)]
use self::engine_packages::{
    EditorBuildPlanFormat, EditorBuildPlanOptions, EnginePackageSyncOptions,
};
#[cfg(test)]
use self::fixtures::{ACCEPTANCE_ACACIA_CLI, ACCEPTANCE_EDITOR_UI_DRIVER};
#[cfg(test)]
use self::kani::whole_tree_source_identity;
use self::process_helpers::exit_status_label;
#[cfg(test)]
use self::ui_session::{
    linux_kde_session_unavailable, linux_kde_session_unavailable_from,
    macos_gui_session_unavailable, macos_gui_session_unavailable_from,
};
#[cfg(test)]
use self::verify::*;
#[cfg(test)]
use self::workspace_artifacts::ArtifactKind;
#[cfg(test)]
use acacia_engine_packages::{
    editor_build_profile_root, editor_cargo_features_for_packages, BundleArtifact,
};
#[cfg(test)]
use acacia_validation::ActionDisposition;
#[cfg(test)]
use wait_timeout::ChildExt;

fn main() -> ExitCode {
    // `cargo run` hands this binary its own package environment, `CARGO` and
    // `OUT_DIR`, and every child cargo would inherit them. Build scripts that
    // watch those names, such as ring's and acacia-acceptance's, would then
    // rerun and rebuild their dependents.
    for (name, _) in env::vars_os() {
        if name.to_str().is_some_and(is_cargo_package_variable) {
            env::remove_var(name);
        }
    }
    let args = env::args().skip(1).collect::<Vec<_>>();
    // A probe reports unavailable apart from failed, which needs its own exit
    // status rather than the one failure every other command shares.
    if args.first().is_some_and(|command| command == "probe") {
        return probe::probe(&args[1..]);
    }
    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("just task: {message}");
            ExitCode::FAILURE
        }
    }
}

/// Without `CARGO`, child builds run `cargo` from PATH, and the rustup proxy
/// there resolves the same toolchain from the inherited `RUSTUP_TOOLCHAIN`.
fn is_cargo_package_variable(name: &str) -> bool {
    name.starts_with("CARGO_PKG_")
        || matches!(
            name,
            "CARGO"
                | "OUT_DIR"
                | "CARGO_MANIFEST_DIR"
                | "CARGO_MANIFEST_PATH"
                | "CARGO_MANIFEST_LINKS"
        )
}

fn run(mut args: Vec<String>) -> Result<(), String> {
    let Some(command) = args.first().cloned() else {
        print_help();
        return Ok(());
    };
    args.remove(0);

    match command.as_str() {
        "acceptance-target-runtime-probe" => {
            target_device_artifacts::stage_target_runtime_probe(args)
        }
        "acceptance-wasm-bindgen" => acceptance_artifacts::stage_wasm_bindgen(args),
        "acceptance-catalog" => acceptance_catalog::qualify(args),
        "acceptance-partition" => acceptance_partition::qualify(args),
        "build-import-fixture" => import_artifacts::provision_build_import_fixture(args),
        "bundle" => acacia_dev_bundle::cmd_bundle(args),
        "bench" => tasks::bench(args),
        "check" => tasks::check(args),
        "coreclr-import-fixture" => import_artifacts::provision_coreclr_import_fixture(args),
        "packages" => tasks::packages(args),
        "copyleft" => copyleft::copyleft(args),
        "dotnet-trx" => dotnet_trx::check(args),
        "external-texture" => external_texture::external_texture(args),
        "feature-check" => cargo_hack::feature_check(args),
        "fixture" => fixtures::stage_fixture(args),
        "formal-materialize" => formal::materialize(args),
        "inspect" => inspect::inspect(
            args,
            acacia_project::manifest::GraphicsSoftwareAdapterPolicy::Forbid,
            None,
        ),
        "_inspect-one" => inspect::inspect_one(args),
        "kani" => kani::run(args),
        "managed-native-ffi" => managed_artifacts::stage_managed_native_ffi(args),
        "miri" => miri::miri(args),
        "mutants" => mutants::mutants(args),
        "nostd-host-probe" => nostd_host_probe::nostd_host_probe(args),
        "plan" => verify::plan(args),
        "produced-artifacts" => workspace_artifacts::produced_artifacts(args),
        "rows" => rows::rows(args),
        "serve-web" => serve_web::serve_web(args),
        "unsafe-budget" => unsafe_budget::unsafe_budget(args),
        "help" | "-h" | "--help" => {
            print_help();
            Ok(())
        }
        other => Err(format!("unknown command '{other}'")),
    }
}

#[derive(Debug, clap::Parser)]
#[command(
    disable_help_flag = true,
    disable_version_flag = true,
    args_override_self = true,
    color = clap::ColorChoice::Never
)]
pub(crate) struct SelectionOptions {
    #[arg(default_value = "all")]
    pub(crate) selection: String,
    #[arg(long)]
    pub(crate) help: bool,
}

impl SelectionOptions {
    pub(crate) fn parse(command: &str, args: &[String]) -> Result<Self, String> {
        let clap_args = acacia_dev_bundle::prepare_clap_args(args, &[]);
        acacia_dev_bundle::parse_clap(command, &clap_args)
    }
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

fn cargo_subcommand_command(subcommand: &str) -> Command {
    let mut command = Command::new("cargo");
    command.env_remove("CARGO_PKG_NAME").arg(subcommand);
    command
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
    println!("just check actions");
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
        let clap_args = acacia_dev_bundle::prepare_clap_args(&args, &[]);
        acacia_dev_bundle::parse_clap("check actions", &clap_args)
    }
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

use std::{
    env,
    path::PathBuf,
    process::{Command, ExitCode},
};
#[cfg(test)]
use std::{
    ffi::OsStr,
    path::Path,
    process::Stdio,
    time::{Duration, Instant},
};

mod acceptance_artifacts;
#[cfg(test)]
#[path = "tests/acceptance_catalog/mod.rs"]
mod acceptance_catalog;
mod actions;
#[cfg(test)]
#[path = "tests/backend_features/mod.rs"]
mod backend_features;
mod bench;
mod cargo_hack;
mod cargo_inventory;
mod cargo_selection;
mod cargo_target;
mod complexity;
#[cfg(test)]
#[path = "tests/dependency_contract/mod.rs"]
mod dependency_contract;
mod dev_tools;
mod docs;
mod engine_packages;
mod external_texture;
mod fixtures;
mod formal;
mod git_source_files;
mod gpu_sources;
mod import_artifacts;
mod inspect;
mod kani;
mod ltc;
mod managed_contract;
mod miri;
mod mutants;
mod nostd_host_probe;
mod probe;
mod process;
mod process_helpers;
mod rows;
mod source_modules;
#[cfg(test)]
#[path = "tests/source_text_ratchet/mod.rs"]
mod source_text_ratchet;
mod step_catalog;
mod target_device_artifacts;
mod tasks;
mod test_artifacts;
mod toolchain;
mod ui_session;
#[cfg(test)]
#[path = "tests/warnings/mod.rs"]
mod warnings;
mod workspace_artifacts;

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
use acacia_engine_packages::{
    editor_build_profile_root, editor_cargo_features_for_packages, BundleArtifact,
};
#[cfg(test)]
use acacia_validation::ActionDisposition;
#[cfg(test)]
use wait_timeout::ChildExt;

fn main() -> ExitCode {
    acacia_dev_bundle::drop_cargo_run_environment();
    let args = env::args().skip(1).collect::<Vec<_>>();
    match args.first().map(String::as_str) {
        // A probe reports unavailable apart from failed, which needs its own
        // exit status rather than the one failure every other command shares.
        Some("probe") => probe::probe(&args[1..]),
        _ => match run(args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                eprintln!("just task: {message}");
                ExitCode::FAILURE
            }
        },
    }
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
        "build-import-fixture" => import_artifacts::provision_build_import_fixture(args),
        "bench" => tasks::bench(args),
        "check" => tasks::check(args),
        "coreclr-import-fixture" => import_artifacts::provision_coreclr_import_fixture(args),
        "docs" => docs::docs(args),
        "packages" => tasks::packages(args),
        "external-texture" => external_texture::external_texture(args),
        "feature-check" => cargo_hack::feature_check(args),
        "fixture" => fixtures::stage_fixture(args),
        "formal-materialize" => formal::materialize(args),
        "inspect" => inspect::inspect(
            args,
            acacia_project::manifest::GraphicsSoftwareAdapterPolicy::Forbid,
        ),
        "_inspect-one" => inspect::inspect_one(args),
        "kani" => kani::run(args),
        "ltc-table" => ltc::ltc_table(args),
        "miri" => miri::miri(args),
        "mutants" => mutants::mutants(args),
        "nostd-host-probe" => nostd_host_probe::nostd_host_probe(args),
        "rows" => rows::rows(args),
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
    command.arg(subcommand);
    command
}

fn print_help() {
    println!("acacia-dev is an internal implementation binary.");
    println!();
    println!("Use Just from the workspace root:");
    println!();
    println!("  just --list");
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

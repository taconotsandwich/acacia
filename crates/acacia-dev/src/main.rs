#[cfg(test)]
use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod acceptance_artifacts;
#[cfg(test)]
#[path = "tests/acceptance_catalog/mod.rs"]
mod acceptance_catalog;
mod actions;
#[cfg(test)]
#[path = "tests/backend_features/mod.rs"]
mod backend_features;
mod cargo_hack;
mod cargo_inventory;
mod cargo_selection;
mod complexity;
#[cfg(test)]
#[path = "tests/dependency_contract/mod.rs"]
mod dependency_contract;
mod engine_packages;
mod external_texture;
mod fixtures;
mod formal;
mod gpu_sources;
mod import_artifacts;
mod inspect;
mod kani;
mod managed_contract;
mod miri;
mod mutants;
mod nostd_host_probe;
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
#[cfg(test)]
#[path = "tests/warnings/mod.rs"]
mod warnings;

#[cfg(test)]
use self::actions::{action_coverage, ActionSpec, CaseKind, ACTIONS};
use self::actions::{actions_json, print_actions};
use self::engine_packages::{editor_build_plan, engine_package_report, engine_package_sync};
#[cfg(test)]
use self::engine_packages::{
    EditorBuildPlanFormat, EditorBuildPlanOptions, EnginePackageSyncOptions,
};
#[cfg(test)]
use acacia_engine_packages::{
    editor_build_profile_root, editor_cargo_features_for_packages, BundleArtifact,
};
#[cfg(test)]
use acacia_validation::ActionDisposition;

fn main() -> ExitCode {
    acacia_dev_support::run_task(run)
}

fn run(mut args: Vec<String>) -> Result<(), String> {
    let Some(command) = args.first().cloned() else {
        acacia_dev_support::print_task_help("acacia-dev");
        return Ok(());
    };
    args.remove(0);

    match command.as_str() {
        "acceptance-target-runtime-probe" => {
            target_device_artifacts::stage_target_runtime_probe(args)
        }
        "acceptance-wasm-bindgen" => acceptance_artifacts::stage_wasm_bindgen(args),
        "build-import-fixture" => import_artifacts::provision_build_import_fixture(args),
        "check" => tasks::check(args),
        "coreclr-import-fixture" => import_artifacts::provision_coreclr_import_fixture(args),
        "packages" => tasks::packages(args),
        "external-texture" => external_texture::external_texture(args),
        "feature-check" => cargo_hack::feature_check(args),
        "fixture" => fixtures::stage_fixture(args),
        "formal-materialize" => formal::materialize(args),
        "inspect" => inspect::inspect(
            args,
            acacia_project::manifest::GraphicsSoftwareAdapterPolicy::Forbid,
        ),
        "_inspect-software-adapter" => inspect::inspect(
            args,
            acacia_project::manifest::GraphicsSoftwareAdapterPolicy::Require,
        ),
        "_inspect-one" => inspect::inspect_one(args),
        "kani" => kani::run(args),
        "miri" => miri::miri(args),
        "mutants" => mutants::mutants(args),
        "nostd-host-probe" => nostd_host_probe::nostd_host_probe(args),
        "rows" => rows::rows(args),
        "help" | "-h" | "--help" => {
            acacia_dev_support::print_task_help("acacia-dev");
            Ok(())
        }
        other => Err(format!("unknown command '{other}'")),
    }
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
        let clap_args = acacia_dev_support::prepare_clap_args(&args, &[]);
        acacia_dev_support::parse_clap("check actions", &clap_args)
    }
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

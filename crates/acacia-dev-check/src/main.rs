#![forbid(unsafe_code)]

#[cfg(test)]
use std::path::{Path, PathBuf};
use std::{env, process::ExitCode};

mod cargo_hack;
mod complexity;
mod engine_packages;
mod external_texture;
mod managed_contract;
mod mutants;
mod nostd_host_probe;
mod tasks;
mod toolchain;

#[cfg(test)]
use self::engine_packages::{
    EditorBuildPlanFormat, EditorBuildPlanOptions, EnginePackageSyncOptions,
};
use self::engine_packages::{editor_build_plan, engine_package_report, engine_package_sync};
#[cfg(test)]
use acacia_engine_packages::{
    BundleArtifact, editor_build_profile_root, editor_cargo_features_for_packages,
};

fn main() -> ExitCode {
    acacia_dev_support::drop_cargo_run_environment();
    let args = env::args().skip(1).collect::<Vec<_>>();
    acacia_dev_support::task_exit(run(args))
}

fn run(mut args: Vec<String>) -> Result<(), String> {
    let Some(command) = args.first().cloned() else {
        acacia_dev_support::print_task_help("acacia-dev-check");
        return Ok(());
    };
    args.remove(0);

    match command.as_str() {
        "check" => tasks::check(args),
        "packages" => tasks::packages(args),
        "external-texture" => external_texture::external_texture(args),
        "feature-check" => cargo_hack::feature_check(args),
        "mutants" => mutants::mutants(args),
        "nostd-host-probe" => nostd_host_probe::nostd_host_probe(args),
        "help" | "-h" | "--help" => {
            acacia_dev_support::print_task_help("acacia-dev-check");
            Ok(())
        }
        other => Err(format!("unknown command '{other}'")),
    }
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

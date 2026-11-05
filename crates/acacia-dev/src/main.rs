#[cfg(test)]
use std::path::{Path, PathBuf};
use std::{env, process::ExitCode};

#[cfg(test)]
#[path = "tests/backend_features/mod.rs"]
mod backend_features;
mod cargo_hack;
mod complexity;
#[cfg(test)]
#[path = "tests/dependency_contract/mod.rs"]
mod dependency_contract;
mod engine_packages;
mod external_texture;
mod inspect;
mod managed_contract;
mod mutants;
mod nostd_host_probe;
#[cfg(test)]
#[path = "tests/source_text_ratchet/mod.rs"]
mod source_text_ratchet;
mod tasks;
mod toolchain;
#[cfg(test)]
#[path = "tests/warnings/mod.rs"]
mod warnings;

use self::engine_packages::{editor_build_plan, engine_package_report, engine_package_sync};
#[cfg(test)]
use self::engine_packages::{
    EditorBuildPlanFormat, EditorBuildPlanOptions, EnginePackageSyncOptions,
};
#[cfg(test)]
use acacia_engine_packages::{
    editor_build_profile_root, editor_cargo_features_for_packages, BundleArtifact,
};

fn main() -> ExitCode {
    acacia_dev_support::drop_cargo_run_environment();
    let args = env::args().skip(1).collect::<Vec<_>>();
    acacia_dev_support::task_exit(run(args))
}

fn run(mut args: Vec<String>) -> Result<(), String> {
    let Some(command) = args.first().cloned() else {
        acacia_dev_support::print_task_help("acacia-dev");
        return Ok(());
    };
    args.remove(0);

    match command.as_str() {
        "check" => tasks::check(args),
        "packages" => tasks::packages(args),
        "external-texture" => external_texture::external_texture(args),
        "feature-check" => cargo_hack::feature_check(args),
        "inspect" => inspect::inspect(
            args,
            acacia_project::manifest::GraphicsSoftwareAdapterPolicy::Forbid,
        ),
        "_inspect-software-adapter" => inspect::inspect(
            args,
            acacia_project::manifest::GraphicsSoftwareAdapterPolicy::Require,
        ),
        "_inspect-one" => inspect::inspect_one(args),
        "mutants" => mutants::mutants(args),
        "nostd-host-probe" => nostd_host_probe::nostd_host_probe(args),
        "help" | "-h" | "--help" => {
            acacia_dev_support::print_task_help("acacia-dev");
            Ok(())
        }
        other => Err(format!("unknown command '{other}'")),
    }
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

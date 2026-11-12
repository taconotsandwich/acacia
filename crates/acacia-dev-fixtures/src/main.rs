#![forbid(unsafe_code)]

use std::{env, process::ExitCode};

use acacia_dev_fixtures::{
    acceptance_artifacts, fixtures, import_artifacts, target_device_artifacts,
};

fn main() -> ExitCode {
    acacia_dev_support::drop_cargo_run_environment();
    let args = env::args().skip(1).collect::<Vec<_>>();
    acacia_dev_support::task_exit(run(args))
}

fn run(mut args: Vec<String>) -> Result<(), String> {
    let Some(command) = args.first().cloned() else {
        acacia_dev_support::print_task_help("acacia-dev-fixtures");
        return Ok(());
    };
    args.remove(0);

    match command.as_str() {
        "acceptance-target-runtime-probe" => {
            target_device_artifacts::stage_target_runtime_probe(args)
        }
        "acceptance-wasm-bindgen" => acceptance_artifacts::stage_wasm_bindgen(args),
        "build-import-fixture" => import_artifacts::provision_build_import_fixture(args),
        "coreclr-import-fixture" => import_artifacts::provision_coreclr_import_fixture(args),
        "fixture" => fixtures::stage_fixture(args),
        "help" | "-h" | "--help" => {
            acacia_dev_support::print_task_help("acacia-dev-fixtures");
            Ok(())
        }
        other => Err(format!("unknown command '{other}'")),
    }
}

#![forbid(unsafe_code)]

use std::{env, process::ExitCode};

use acacia_dev_fixtures::{fixtures, import_artifacts, wasm_bindgen_cli};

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
        "build-import-fixture" => {
            import_artifacts::provision_build_import_fixture(args).map_err(|error| error.to_string())
        }
        "coreclr-import-fixture" => {
            import_artifacts::provision_coreclr_import_fixture(args).map_err(|error| error.to_string())
        }
        "fixture" => fixtures::stage_fixture(args).map_err(|error| error.to_string()),
        "help" | "-h" | "--help" => {
            acacia_dev_support::print_task_help("acacia-dev-fixtures");
            Ok(())
        }
        "wasm-bindgen" => wasm_bindgen_cli::stage_wasm_bindgen(args).map_err(|error| error.to_string()),
        other => Err(format!("unknown command '{other}'")),
    }
}

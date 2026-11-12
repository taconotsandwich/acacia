#![forbid(unsafe_code)]

use std::{env, process::ExitCode};

fn main() -> ExitCode {
    acacia_dev_support::drop_cargo_run_environment();
    let overrides = acacia_build::EnvOverrides::read(|name| env::var_os(name));
    match acacia_dev_bundle::cmd_bundle(env::args().skip(1).collect(), overrides) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("just bundle: {message}");
            ExitCode::FAILURE
        }
    }
}

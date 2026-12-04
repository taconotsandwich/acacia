#![forbid(unsafe_code)]

use std::{env, process::ExitCode};

mod cargo_hack;
mod complexity;
mod external_texture;
mod mutants;
mod nostd_host_probe;
mod profile_run;
mod tasks;
mod toolchain;

fn main() -> ExitCode {
    // The runner hands each test binary cargo's environment as it is, its
    // `CARGO_*` package variables included, so it starts before they go.
    #[cfg(target_os = "linux")]
    if env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(mutants::RUNNER)) {
        return mutants::runner::run(env::args_os().skip(2).collect());
    }
    acacia_dev_support::drop_cargo_run_environment();
    let args = env::args().skip(1).collect::<Vec<_>>();
    if args.first().map(String::as_str) == Some("profile-run") {
        return profile_run::run(args.into_iter().skip(1).collect());
    }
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

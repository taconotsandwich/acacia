#![forbid(unsafe_code)]
use std::{env, process::ExitCode};
mod bench;

fn main() -> ExitCode {
    acacia_dev_support::drop_cargo_run_environment();
    let mut args = env::args().skip(1).collect::<Vec<_>>();
    acacia_dev_support::trim_separator(&mut args);
    let action = if args.first().is_none_or(|arg| arg == "--help" || arg == "-h") {
        "help".to_owned()
    } else {
        args.remove(0)
    };
    let status = match bench::command_status::Destination::from_environment() {
        Ok(status) => status,
        Err(error) => return acacia_dev_support::task_exit(Err(error)),
    };
    let result = bench::execute(&action, args);
    if let Some(status) = status
        && let Err(error) = status.record(&action, &result)
    {
        return acacia_dev_support::task_exit(Err(error));
    }
    match result {
        Ok(false) => ExitCode::SUCCESS,
        Ok(true) => ExitCode::from(3),
        Err(failure) => {
            let failed = acacia_dev_support::task_exit(Err(failure.message));
            if failure.unavailable {
                ExitCode::from(bench::UNAVAILABLE_EXIT)
            } else {
                failed
            }
        }
    }
}

#[cfg(test)]
use bench::test_support;

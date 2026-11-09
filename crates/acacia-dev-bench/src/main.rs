#![forbid(unsafe_code)]

use std::{env, process::ExitCode};

use acacia_dev_support::{simple_task, trim_separator};

mod bench;

fn main() -> ExitCode {
    acacia_dev_support::drop_cargo_run_environment();
    let args = env::args().skip(1).collect::<Vec<_>>();
    acacia_dev_support::task_exit(run(args))
}

fn run(mut args: Vec<String>) -> Result<(), String> {
    trim_separator(&mut args);
    match args.first().map(String::as_str) {
        Some("list") => {
            args.remove(0);
            bench::list(args)
        }
        Some("check") => {
            args.remove(0);
            simple_task(
                "bench check",
                "Validate the benchmark registry without running benchmarks.",
                args,
                || bench::check(Vec::new()),
            )
        }
        _ => bench::bench(args),
    }
}

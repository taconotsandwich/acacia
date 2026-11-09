#![forbid(unsafe_code)]

use std::{env, process::ExitCode};

mod ltc;

fn main() -> ExitCode {
    acacia_dev_support::drop_cargo_run_environment();
    let args = env::args().skip(1).collect::<Vec<_>>();
    acacia_dev_support::task_exit(ltc::ltc_table(args))
}

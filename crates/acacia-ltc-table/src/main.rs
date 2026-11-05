use std::process::ExitCode;

mod ltc;

fn main() -> ExitCode {
    acacia_dev_support::run_task(ltc::ltc_table)
}

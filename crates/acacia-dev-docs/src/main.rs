use std::process::ExitCode;

mod docs;

fn main() -> ExitCode {
    acacia_dev_support::run_task(docs::docs)
}

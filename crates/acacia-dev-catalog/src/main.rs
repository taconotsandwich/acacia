use std::{env, process::ExitCode};

fn main() -> ExitCode {
    acacia_dev_support::drop_cargo_run_environment();
    let args = env::args().skip(1).collect::<Vec<_>>();
    acacia_dev_support::task_exit(match args.as_slice() {
        [command] if command == "build-groups" => {
            acacia_dev_catalog::step_catalog::print_build_groups()
        }
        _ => acacia_dev_catalog::rows::rows(args),
    })
}

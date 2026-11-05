use std::{env, process::ExitCode};

fn main() -> ExitCode {
    acacia_dev_support::drop_cargo_run_environment();
    let args = env::args().skip(1).collect::<Vec<_>>();
    acacia_dev_support::task_exit(run(args))
}

fn run(mut args: Vec<String>) -> Result<(), String> {
    let Some(command) = args.first().cloned() else {
        acacia_dev_support::print_task_help("acacia-dev");
        return Ok(());
    };
    args.remove(0);

    match command.as_str() {
        "help" | "-h" | "--help" => {
            acacia_dev_support::print_task_help("acacia-dev");
            Ok(())
        }
        other => Err(format!("unknown command '{other}'")),
    }
}

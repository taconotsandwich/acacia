use std::{env, process::ExitCode};

#[cfg(test)]
#[path = "tests/backend_features/mod.rs"]
mod backend_features;
#[cfg(test)]
#[path = "tests/dependency_contract/mod.rs"]
mod dependency_contract;
mod inspect;
#[cfg(test)]
#[path = "tests/source_text_ratchet/mod.rs"]
mod source_text_ratchet;
#[cfg(test)]
#[path = "tests/warnings/mod.rs"]
mod warnings;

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
        "inspect" => inspect::inspect(
            args,
            acacia_project::manifest::GraphicsSoftwareAdapterPolicy::Forbid,
        ),
        "_inspect-software-adapter" => inspect::inspect(
            args,
            acacia_project::manifest::GraphicsSoftwareAdapterPolicy::Require,
        ),
        "_inspect-one" => inspect::inspect_one(args),
        "help" | "-h" | "--help" => {
            acacia_dev_support::print_task_help("acacia-dev");
            Ok(())
        }
        other => Err(format!("unknown command '{other}'")),
    }
}

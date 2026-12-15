use std::{env, process::ExitCode};

mod actions;
mod formal;
mod kani;
mod miri;

#[cfg(test)]
use self::actions::{ACTIONS, ActionSpec, CaseKind, action_coverage};
use self::actions::{actions_json, print_actions};
#[cfg(test)]
use acacia_validation::ActionDisposition;

fn main() -> ExitCode {
    acacia_dev_support::drop_cargo_run_environment();
    let args = env::args().skip(1).collect::<Vec<_>>();
    acacia_dev_support::task_exit(run(args))
}

fn run(mut args: Vec<String>) -> Result<(), String> {
    let Some(command) = args.first().cloned() else {
        acacia_dev_support::print_task_help("acacia-dev-formal");
        return Ok(());
    };
    args.remove(0);

    match command.as_str() {
        "actions" => actions(args),
        "formal-materialize" => formal::materialize(args),
        "kani" => kani::run(args),
        "miri" => miri::miri(args),
        "help" | "-h" | "--help" => {
            acacia_dev_support::print_task_help("acacia-dev-formal");
            Ok(())
        }
        other => Err(format!("unknown command '{other}'")),
    }
}

fn actions(args: Vec<String>) -> Result<(), String> {
    let options = ActionOptions::parse(args)?;
    if options.help {
        print_actions_help();
    } else if options.json {
        println!("{}", actions_json()?);
    } else {
        print_actions(options.coverage)?;
    }
    Ok(())
}

fn print_actions_help() {
    println!("just check actions");
    println!();
    println!("  --coverage  include runnable/deferred/not-implemented coverage metadata");
    println!("  --json      emit machine-readable action inventory with coverage metadata");
    println!("  --help      show this help");
}

#[derive(Clone, Debug, Default, Eq, PartialEq, clap::Parser)]
#[command(
    disable_help_flag = true,
    disable_version_flag = true,
    args_override_self = true,
    color = clap::ColorChoice::Never
)]
struct ActionOptions {
    #[arg(long)]
    coverage: bool,
    #[arg(long)]
    json: bool,
    #[arg(long)]
    help: bool,
}

impl ActionOptions {
    fn parse(args: Vec<String>) -> Result<Self, String> {
        let clap_args = acacia_dev_support::prepare_clap_args(&args, &[]);
        acacia_dev_support::parse_clap("check actions", &clap_args).map_err(|error| error.to_string())
    }
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

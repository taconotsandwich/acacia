use std::{env, process::ExitCode};

const USAGE: &str = "usage: acacia-acceptance <partition|catalog> <argument>...";

fn main() -> ExitCode {
    let args = env::args().skip(1).collect::<Vec<_>>();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("acacia-acceptance: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let (command, args) = args.split_first().ok_or(USAGE)?;
    match command.as_str() {
        "partition" => println!("{}", acacia_acceptance::check_partition_evidence(args)?),
        "catalog" => println!("{}", acacia_acceptance::check_catalog_evidence(args)?),
        other => return Err(format!("unknown command `{other}`; {USAGE}")),
    }
    Ok(())
}

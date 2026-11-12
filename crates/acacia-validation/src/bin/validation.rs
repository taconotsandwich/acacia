#![forbid(unsafe_code)]

#[path = "validation_cli.rs"]
mod validation_cli;

fn main() {
    let mut stdout = std::io::stdout().lock();
    let mut stderr = std::io::stderr().lock();
    let exit_code = validation_cli::run(std::env::args_os().skip(1), &mut stdout, &mut stderr);
    std::process::exit(exit_code);
}

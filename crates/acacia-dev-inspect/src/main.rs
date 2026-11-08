use std::{env, process::ExitCode};

use acacia_project::manifest::GraphicsSoftwareAdapterPolicy;

mod inspect;

fn main() -> ExitCode {
    acacia_dev_support::drop_cargo_run_environment();
    // SAFETY: `main` has started no thread, and the relaunch above starts none.
    unsafe { acacia_editor_cli::enable_modifiable_assemblies() };
    acacia_editor_cli::EnvOverrides::read(|name| env::var_os(name)).install();
    let args = env::args().skip(1).collect::<Vec<_>>();
    acacia_dev_support::task_exit(run(args))
}

fn run(mut args: Vec<String>) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("_inspect-software-adapter") => {
            args.remove(0);
            inspect::inspect(args, GraphicsSoftwareAdapterPolicy::Require)
        }
        Some("_inspect-one") => {
            args.remove(0);
            inspect::inspect_one(args)
        }
        _ => inspect::inspect(args, GraphicsSoftwareAdapterPolicy::Forbid),
    }
}

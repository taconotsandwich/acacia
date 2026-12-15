#![forbid(unsafe_code)]
use acacia_dev_support::trim_separator;
#[cfg(test)]
use std::path::PathBuf;
use std::{env, path::Path, process::ExitCode};
mod engine_packages;
mod managed_contract;
#[cfg(test)]
use self::engine_packages::{EditorBuildPlanFormat, EditorBuildPlanOptions, EnginePackageSyncOptions};
use self::engine_packages::{editor_build_plan, engine_package_report, engine_package_sync};
#[cfg(test)]
use acacia_engine_packages::{BundleArtifact, editor_build_profile_root, editor_cargo_features_for_packages};

fn main() -> ExitCode {
    acacia_dev_support::drop_cargo_run_environment();
    let args = env::args().skip(1).collect::<Vec<_>>();
    acacia_dev_support::task_exit(run(args))
}
fn run(args: Vec<String>) -> Result<(), String> {
    if let [command, root, destination] = args.as_slice()
        && command == "capture-identity"
    {
        let identity = acacia_engine_identity::capture::from_source(Path::new(root)).map_err(|e| e.to_string())?;
        acacia_engine_identity::capture::write(Path::new(destination), &identity).map_err(|e| e.to_string())?;
        println!("{}", serde_json::to_string(&identity).map_err(|e| e.to_string())?);
        return Ok(());
    }
    packages(args)
}
fn packages(mut args: Vec<String>) -> Result<(), String> {
    trim_separator(&mut args);
    match args.first().map(String::as_str) {
        Some("managed") => {
            args.remove(0);
            crate::managed_contract::run(args)
        }
        Some("sync") => {
            args.remove(0);
            crate::engine_package_sync(args)
        }
        Some("plan") => {
            args.remove(0);
            crate::editor_build_plan(args)
        }
        _ => crate::engine_package_report(args),
    }
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

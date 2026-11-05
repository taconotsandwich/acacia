use std::{
    io,
    path::Path,
    process::{Command, Output},
};

use acacia_dev_support::dev_tools::{INSTALL_HINT, PINS};

#[path = "cargo_hack/matrix.rs"]
pub(crate) mod matrix;

#[path = "cargo_hack/lockfile.rs"]
mod lockfile;

#[path = "cargo_hack/selections.rs"]
mod selections;

#[path = "cargo_hack/platforms.rs"]
mod platforms;

#[path = "cargo_hack/snapshot.rs"]
mod snapshot;
pub(crate) use snapshot::SourceSnapshot;

fn require_version(
    root: &Path,
    run: impl FnOnce(&mut Command) -> io::Result<Output>,
) -> Result<(), String> {
    let version = &PINS.cargo_hack;
    let mut command = Command::new("cargo");
    command.args(["hack", "--version"]).current_dir(root);
    let output = run(&mut command)
        .map_err(|error| format!("cargo-hack {version} is required: {error}; {INSTALL_HINT}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo-hack {version} is required; {INSTALL_HINT}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    validate_version(&String::from_utf8_lossy(&output.stdout), version)
}

/// Runs one feature coverage check as the verifier does: in a disposable copy
/// of the sources, with the shared feature cache, refusing a lockfile that
/// gained packages.
pub(crate) fn feature_check(args: Vec<String>) -> Result<(), String> {
    if args.len() < 3 || args[0] != "cargo" || args[1] != "hack" {
        return Err("usage: acacia-dev feature-check cargo hack <args>...".to_owned());
    }
    let root = acacia_dev_support::workspace_root()?;
    let run = |command: &mut Command| command.output();
    require_version(&root, run)?;
    let snapshot = SourceSnapshot::prepare(&root, run)?;
    let mut command = Command::new("cargo");
    command.args(&args[1..]);
    snapshot.configure_check(&mut command);
    let status = command
        .status()
        .map_err(|error| format!("run cargo hack: {error}"))?;
    snapshot.finish(status.success())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("cargo hack failed with {status}"))
    }
}

fn validate_version(output: &str, version: &str) -> Result<(), String> {
    if output.split_whitespace().collect::<Vec<_>>() == ["cargo-hack", version] {
        Ok(())
    } else {
        Err(format!(
            "expected cargo-hack {version}, found {:?}; {INSTALL_HINT}",
            output.trim()
        ))
    }
}

#[cfg(test)]
#[path = "tests/cargo_hack/mod.rs"]
mod tests;

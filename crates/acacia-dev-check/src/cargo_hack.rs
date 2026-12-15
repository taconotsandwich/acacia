use std::{
    env, io,
    path::Path,
    process::{Command, Output},
};

use acacia_dev_support::dev_tools::{INSTALL_HINT, PINS};

#[path = "cargo_hack/lockfile.rs"]
mod lockfile;

#[path = "cargo_hack/snapshot.rs"]
mod snapshot;
pub(crate) use snapshot::SourceSnapshot;

fn require_version(root: &Path, run: impl FnOnce(&mut Command) -> io::Result<Output>) -> Result<(), String> {
    let version = &PINS.cargo_hack;
    let mut command = Command::new("cargo");
    command.args(["hack", "--version"]).current_dir(root);
    let output =
        run(&mut command).map_err(|error| format!("cargo-hack {version} is required: {error}; {INSTALL_HINT}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo-hack {version} is required; {INSTALL_HINT}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    validate_version(&String::from_utf8_lossy(&output.stdout), version)
}

/// Runs one feature coverage check as the verifier does: in its lane's source
/// copy and feature cache, refusing a lockfile that gained packages. Each copy
/// stays in TMPDIR between rows and runs, so the checkout's next row reuses it.
pub(crate) fn feature_check(args: Vec<String>) -> Result<(), String> {
    if args.len() < 3 || args[0] != "cargo" || args[1] != "hack" {
        return Err("usage: acacia-dev-check feature-check cargo hack <args>...".to_owned());
    }
    let lanes =
        acacia_dev_support::positive_env_usize("ACACIA_CHECK_JOBS", env::var_os("ACACIA_CHECK_JOBS").as_deref(), 1)
            .map_err(|error| error.to_string())?;
    let root = acacia_dev_support::workspace_root().map_err(|error| error.to_string())?;
    let run = |command: &mut Command| command.output();
    require_version(&root, run)?;
    let snapshot = SourceSnapshot::prepare(&root, &env::temp_dir(), lanes, run)?;
    let mut command = Command::new("cargo");
    command.args(&args[1..]);
    snapshot.configure_check(&mut command);
    let status = command.status().map_err(|error| format!("run cargo hack: {error}"))?;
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

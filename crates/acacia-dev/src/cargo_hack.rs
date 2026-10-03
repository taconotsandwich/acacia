use std::{
    io,
    path::Path,
    process::{Command, Output},
};

use crate::dev_tools::{INSTALL_HINT, PINS};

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
pub(crate) use snapshot::{SourceSnapshot, TARGET_DIR};

pub(crate) fn require_version(
    root: &Path,
    run: impl FnOnce(&mut Command) -> io::Result<Output>,
) -> Result<(), String> {
    let version = &PINS.cargo_hack;
    let mut command = Command::new("cargo");
    command
        .args(["hack", "--version"])
        .env_remove("CARGO_PKG_NAME")
        .current_dir(root);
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
    let root = crate::workspace_root()?;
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
mod tests {
    use super::*;

    #[test]
    fn version_requires_the_exact_executable_release() {
        assert!(validate_version("cargo-hack 0.6.45\n", "0.6.45").is_ok());
        for output in [
            "cargo-hack 0.6.44",
            "cargo-hack 0.6.450",
            "cargo-hack 0.6.45-dev",
            "",
        ] {
            assert!(validate_version(output, "0.6.45")
                .unwrap_err()
                .contains(INSTALL_HINT));
        }
        for kind in [io::ErrorKind::TimedOut, io::ErrorKind::Interrupted] {
            let error = require_version(Path::new("."), |command| {
                assert_eq!(command.get_program(), "cargo");
                assert_eq!(
                    command.get_args().collect::<Vec<_>>(),
                    ["hack", "--version"]
                );
                assert_eq!(command.get_current_dir(), Some(Path::new(".")));
                Err(io::Error::new(kind, "supervisor stopped version probe"))
            })
            .unwrap_err();
            assert!(
                error.contains("supervisor stopped version probe"),
                "{error}"
            );
        }
    }
}

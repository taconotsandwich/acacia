use std::{
    io,
    path::Path,
    process::{Command, Output},
};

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

pub(crate) const VERSION: &str = "0.6.45";
const INSTALL_HINT: &str = "cargo install --locked cargo-hack --version '=0.6.45'";

pub(crate) fn require_version(
    root: &Path,
    run: impl FnOnce(&mut Command) -> io::Result<Output>,
) -> Result<(), String> {
    let mut command = Command::new("cargo");
    command
        .args(["hack", "--version"])
        .env_remove("CARGO_PKG_NAME")
        .current_dir(root);
    let output = run(&mut command)
        .map_err(|error| format!("cargo-hack {VERSION} is required: {error}; {INSTALL_HINT}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo-hack {VERSION} is required; {INSTALL_HINT}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    validate_version(&String::from_utf8_lossy(&output.stdout))
}

fn validate_version(output: &str) -> Result<(), String> {
    if output.split_whitespace().collect::<Vec<_>>() == ["cargo-hack", VERSION] {
        Ok(())
    } else {
        Err(format!(
            "expected cargo-hack {VERSION}, found {:?}; {INSTALL_HINT}",
            output.trim()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_requires_the_exact_executable_release() {
        assert!(validate_version("cargo-hack 0.6.45\n").is_ok());
        for output in [
            "cargo-hack 0.6.44",
            "cargo-hack 0.6.450",
            "cargo-hack 0.6.45-dev",
            "",
        ] {
            assert!(validate_version(output).unwrap_err().contains(INSTALL_HINT));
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

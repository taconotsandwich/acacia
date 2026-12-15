use std::{
    fmt,
    path::Path,
    process::{Command, ExitStatus},
};

#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;

use super::BundleError;

pub(super) fn run_status(root: &Path, program: &str, args: &[String]) -> Result<(), BundleError> {
    let mut command = Command::new(program);
    command.current_dir(root);
    run_prepared_status(program, command, args)
}

pub(super) fn run_prepared_status(label: &str, mut command: Command, args: &[String]) -> Result<(), BundleError> {
    let status = command
        .args(args)
        .status()
        .map_err(|source| BundleError::StartCommand {
            program: label.to_owned(),
            source,
        })?;
    if status.success() {
        Ok(())
    } else {
        Err(BundleError::CommandFailed {
            program: label.to_owned(),
            args: args.to_vec(),
            status,
        })
    }
}

pub(super) fn format_exit_status(status: ExitStatus, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    if let Some(code) = status.code() {
        return write!(f, "exit status {code}");
    }
    #[cfg(unix)]
    if let Some(signal) = status.signal() {
        return write!(f, "terminated by signal {signal}");
    }
    f.write_str("process failed without an exit code")
}

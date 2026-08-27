use std::{env, path::Path, process::Command};

#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;

pub(super) fn require_tool_in_path(tool: &str) -> Result<(), String> {
    // `find_executable` reports a missing tool and an unset `PATH` the same
    // way, so the environment is checked first to keep the two messages apart.
    if env::var_os("PATH").is_none() {
        return Err("PATH is not set".to_string());
    }
    if acacia_fs::find_executable(tool).is_some() {
        return Ok(());
    }
    Err(format!("{tool} is required"))
}

pub(super) fn run_status(root: &Path, program: &str, args: &[String]) -> Result<(), String> {
    let mut command = Command::new(program);
    command.current_dir(root);
    run_prepared_status(program, command, args)
}

pub(super) fn run_prepared_status(
    label: &str,
    mut command: Command,
    args: &[String],
) -> Result<(), String> {
    let status = command
        .args(args)
        .status()
        .map_err(|err| format!("failed to start {label}: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "{label} {} failed with {}",
            args.join(" "),
            exit_status_label(status)
        ))
    }
}

fn exit_status_label(status: std::process::ExitStatus) -> String {
    if let Some(code) = status.code() {
        return format!("exit status {code}");
    }
    #[cfg(unix)]
    if let Some(signal) = status.signal() {
        return format!("terminated by signal {signal}");
    }
    "process failed without an exit code".to_string()
}

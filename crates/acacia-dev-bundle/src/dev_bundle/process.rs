use std::{env, path::Path, process::Command};

#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;

pub(super) fn require_tool_in_path(tool: &str) -> Result<(), String> {
    let paths = env::var_os("PATH").ok_or_else(|| "PATH is not set".to_string())?;
    if env::split_paths(&paths).any(|path| path.join(tool).is_file()) {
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

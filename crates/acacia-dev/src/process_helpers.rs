#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;

pub(super) fn exit_status_label(status: std::process::ExitStatus) -> String {
    if let Some(code) = status.code() {
        return format!("exit status {code}");
    }
    #[cfg(unix)]
    if let Some(signal) = status.signal() {
        return format!("terminated by signal {signal}");
    }
    "process failed without an exit code".to_string()
}

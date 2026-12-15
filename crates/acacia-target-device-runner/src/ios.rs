use std::{
    fs,
    ops::ControlFlow,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

use tempfile::TempDir;

use crate::{
    cli::IosSimOptions,
    device::{
        CLEANUP_TIMEOUT, DEVICE_LEASE_TIMEOUT, POLL_INTERVAL, RunnerError, TargetKind, acquire_device_lease,
        find_error_line, find_executable, missing_markers, parse_single_booted_simulator, resolve_device_id,
        run_command, simulator_state, wait_until, write_log_file,
    },
};

const IOS_DEVICE_ID_ENV: &str = "ACACIA_ACCEPTANCE_IOS_DEVICE_ID";
const BOOT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(180);

const DEFAULT_EXPECTED_LOGS: [&str; 5] = [
    "starting Acacia project",
    "graphics backend:",
    "loaded startup node",
    "frame schedule complete",
    "renders=1",
];

const ERROR_PATTERNS: [&str; 7] = [
    "acacia runtime failed",
    "graphics startup failed",
    "failed to mount runtime asset data",
    "failed to load project settings",
    "render graph execution failed",
    "render pipeline validation failed",
    "failed to present surface frame",
];

pub fn run(options: IosSimOptions) -> Result<(), RunnerError> {
    let xcrun =
        find_executable("xcrun").ok_or_else(|| RunnerError::DeviceRun("could not find `xcrun` on PATH".to_owned()))?;
    let udid = resolve_device_id(
        options.device.as_deref(),
        IOS_DEVICE_ID_ENV,
        |key| std::env::var_os(key),
        || discover_booted_simulator(&xcrun),
    )?;
    let _lease = acquire_device_lease(
        TargetKind::IosSimulator,
        &udid,
        &options.bundle_id,
        Instant::now() + DEVICE_LEASE_TIMEOUT,
    )?;

    let mut session = IosSimSession {
        xcrun,
        udid: udid.clone(),
        bundle_id: options.bundle_id.clone(),
        booted_by_session: false,
        install_attempted: false,
        install_succeeded: false,
        closed: false,
    };

    let expected: Vec<String> = if options.expect_logs.is_empty() {
        DEFAULT_EXPECTED_LOGS.iter().map(|s| (*s).to_owned()).collect()
    } else {
        options.expect_logs.clone()
    };

    let deadline = Instant::now() + options.timeout;
    let outcome = execute_session(&mut session, &options, &expected, deadline);
    let cleanup = session.close();
    match (outcome, cleanup) {
        (Ok(summary), Ok(())) => {
            println!("ios-runner: verified {} on {udid} ({summary})", options.bundle_id);
            Ok(())
        }
        (Err(error), _) => Err(error),
        (Ok(_), Err(cleanup_error)) => Err(cleanup_error),
    }
}

fn discover_booted_simulator(xcrun: &Path) -> Result<String, RunnerError> {
    let json_text = simctl_list_json(xcrun, Instant::now() + CLEANUP_TIMEOUT)?;
    parse_single_booted_simulator(&json_text)
}

fn simctl_list_json(xcrun: &Path, deadline: Instant) -> Result<String, RunnerError> {
    let mut cmd = Command::new(xcrun);
    cmd.args(["simctl", "list", "devices", "available", "--json"]);
    let output = run_command(&mut cmd, "xcrun simctl list devices", deadline)?;
    if !output.status.success() {
        return Err(RunnerError::DeviceRun(format!(
            "`xcrun simctl list devices` failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn ensure_booted(session: &mut IosSimSession) -> Result<(), RunnerError> {
    let boot_deadline = Instant::now() + BOOT_TIMEOUT;
    let list_json = simctl_list_json(&session.xcrun, boot_deadline)?;
    let state = simulator_state(&list_json, &session.udid)?.ok_or_else(|| {
        RunnerError::DeviceRun(format!(
            "iOS simulator {} not found in `simctl list devices available`",
            session.udid
        ))
    })?;
    if state != "Booted" {
        let mut boot = Command::new(&session.xcrun);
        boot.args(["simctl", "boot", &session.udid]);
        let output = run_command(&mut boot, "xcrun simctl boot", boot_deadline)?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            if !stderr.contains("Unable to boot device in current state: Booted") {
                return Err(RunnerError::DeviceRun(format!(
                    "`xcrun simctl boot {}` failed ({}): {}",
                    session.udid,
                    output.status,
                    stderr.trim()
                )));
            }
        } else {
            session.booted_by_session = true;
        }
        let mut bootstatus = Command::new(&session.xcrun);
        bootstatus.args(["simctl", "bootstatus", &session.udid, "-b"]);
        let status = run_command(&mut bootstatus, "xcrun simctl bootstatus", boot_deadline)?;
        if !status.status.success() {
            return Err(RunnerError::DeviceRun(format!(
                "`xcrun simctl bootstatus {}` failed ({}): {}",
                session.udid,
                status.status,
                String::from_utf8_lossy(&status.stderr).trim()
            )));
        }
    }
    Ok(())
}

fn execute_session(
    session: &mut IosSimSession,
    options: &IosSimOptions,
    expected: &[String],
    deadline: Instant,
) -> Result<String, RunnerError> {
    ensure_booted(session)?;

    session.install_attempted = true;
    let mut install = Command::new(&session.xcrun);
    install
        .arg("simctl")
        .arg("install")
        .arg(&session.udid)
        .arg(&options.app);
    let install_out = run_command(&mut install, "xcrun simctl install", deadline)?;
    if !install_out.status.success() {
        return Err(RunnerError::DeviceRun(format!(
            "`xcrun simctl install {} {}` failed ({}): {}",
            session.udid,
            options.app.display(),
            install_out.status,
            String::from_utf8_lossy(&install_out.stderr).trim()
        )));
    }
    session.install_succeeded = true;

    let capture_dir =
        TempDir::new().map_err(|error| RunnerError::DeviceRun(format!("create iOS log capture directory: {error}")))?;
    let stdout_path = capture_dir.path().join("stdout.log");
    let stderr_path = capture_dir.path().join("stderr.log");
    fs::write(&stdout_path, b"")
        .and_then(|()| fs::write(&stderr_path, b""))
        .map_err(|error| RunnerError::DeviceRun(format!("initialize iOS log capture files: {error}")))?;

    let launch_stdout = launch_app(
        &session.xcrun,
        &session.udid,
        &options.bundle_id,
        &stdout_path,
        &stderr_path,
        deadline,
    )?;

    let mut last_logs = String::new();
    let result = wait_until(deadline, POLL_INTERVAL, |poll_deadline| {
        let combined = collect_logs(
            &session.xcrun,
            &session.udid,
            &options.app_name,
            &stdout_path,
            &stderr_path,
            poll_deadline,
        );
        last_logs = combined.clone();
        if let Some(failure) = detect_failure(&combined) {
            return Err(RunnerError::DeviceRun(format!(
                "exported iOS app {} logged a runtime/render failure ({failure}):\n{combined}",
                options.bundle_id
            )));
        }
        if missing_markers(&combined, expected).is_empty() {
            return Ok(ControlFlow::Break(combined));
        }
        Ok(ControlFlow::Continue(()))
    });

    match result {
        Ok(logs) => {
            if let Some(path) = options.log_out.as_deref() {
                write_log_file(path, &logs)?;
            }
            let pid = launch_stdout.trim();
            Ok(if pid.is_empty() {
                format!("log_bytes={}", logs.len())
            } else {
                format!("{pid}, log_bytes={}", logs.len())
            })
        }
        Err(_) => {
            if let Some(path) = options.log_out.as_deref() {
                let _ = write_log_file(path, &last_logs);
            }
            let missing = missing_markers(&last_logs, expected);
            if !missing.is_empty() {
                return Err(RunnerError::DeviceRun(format!(
                    "timed out waiting for iOS Simulator logs ({}) on {}:\n{last_logs}",
                    missing.join(", "),
                    options.bundle_id
                )));
            }
            result.map(|logs| format!("log_bytes={}", logs.len()))
        }
    }
}

fn launch_app(
    xcrun: &Path,
    udid: &str,
    bundle_id: &str,
    stdout_path: &Path,
    stderr_path: &Path,
    deadline: Instant,
) -> Result<String, RunnerError> {
    let mut cmd = Command::new(xcrun);
    cmd.arg("simctl")
        .arg("launch")
        .arg("--terminate-running-process")
        .arg(format!("--stdout={}", stdout_path.display()))
        .arg(format!("--stderr={}", stderr_path.display()))
        .arg(udid)
        .arg(bundle_id)
        .env("SIMCTL_CHILD_RUST_LOG", "info,acacia_winit::frame=trace");
    let output = run_command(&mut cmd, "xcrun simctl launch", deadline)?;
    if !output.status.success() {
        return Err(RunnerError::DeviceRun(format!(
            "`xcrun simctl launch {udid} {bundle_id}` failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn collect_logs(
    xcrun: &Path,
    udid: &str,
    app_name: &str,
    stdout_path: &Path,
    stderr_path: &Path,
    deadline: Instant,
) -> String {
    let stdout = fs::read_to_string(stdout_path).unwrap_or_default();
    let stderr = fs::read_to_string(stderr_path).unwrap_or_default();
    let mut combined = String::new();
    if !stdout.is_empty() {
        combined.push_str(&stdout);
    }
    if !stderr.is_empty() {
        if !combined.is_empty() && !combined.ends_with('\n') {
            combined.push('\n');
        }
        combined.push_str(&stderr);
    }
    if combined.is_empty()
        && let Some(os_log) = simctl_log_show(xcrun, udid, app_name, deadline)
    {
        combined.push_str(&os_log);
    }
    combined
}

fn simctl_log_show(xcrun: &Path, udid: &str, app_name: &str, deadline: Instant) -> Option<String> {
    let mut cmd = Command::new(xcrun);
    cmd.args([
        "simctl",
        "spawn",
        udid,
        "log",
        "show",
        "--last",
        "1m",
        "--style",
        "compact",
        "--predicate",
        &format!("process == \"{app_name}\""),
    ]);
    let output = run_command(&mut cmd, "xcrun simctl spawn log show", deadline).ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

pub fn detect_failure(logs: &str) -> Option<&str> {
    find_error_line(logs, &ERROR_PATTERNS)
        .or_else(|| find_error_line(logs, &["Terminating app due to uncaught exception", "EXC_CRASH"]))
}

struct IosSimSession {
    xcrun: PathBuf,
    udid: String,
    bundle_id: String,
    booted_by_session: bool,
    install_attempted: bool,
    install_succeeded: bool,
    closed: bool,
}

impl IosSimSession {
    fn close(&mut self) -> Result<(), RunnerError> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        let deadline = Instant::now() + CLEANUP_TIMEOUT;
        let mut failure = None;
        if self.install_attempted {
            let mut terminate = Command::new(&self.xcrun);
            terminate.args(["simctl", "terminate", &self.udid, &self.bundle_id]);
            let _ = run_command(&mut terminate, "xcrun simctl terminate", deadline);

            let mut uninstall = Command::new(&self.xcrun);
            uninstall.args(["simctl", "uninstall", &self.udid, &self.bundle_id]);
            match run_command(&mut uninstall, "xcrun simctl uninstall", deadline) {
                Ok(output) if output.status.success() => {}
                Ok(output) if self.install_succeeded => {
                    failure = Some(RunnerError::DeviceRun(format!(
                        "`xcrun simctl uninstall {} {}` failed ({}): {}",
                        self.udid,
                        self.bundle_id,
                        output.status,
                        String::from_utf8_lossy(&output.stderr).trim()
                    )));
                }
                Ok(_) => {}
                Err(error) if self.install_succeeded => failure = Some(error),
                Err(_) => {}
            }
        }
        if self.booted_by_session {
            let mut shutdown = Command::new(&self.xcrun);
            shutdown.args(["simctl", "shutdown", &self.udid]);
            let _ = run_command(&mut shutdown, "xcrun simctl shutdown", deadline);
        }
        match failure {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

impl Drop for IosSimSession {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[cfg(test)]
#[path = "tests/ios/mod.rs"]
mod tests;

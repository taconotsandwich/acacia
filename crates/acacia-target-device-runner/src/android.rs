use std::{
    ops::ControlFlow,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

use crate::{
    cli::AndroidOptions,
    device::{
        CLEANUP_TIMEOUT, DEVICE_LEASE_TIMEOUT, POLL_INTERVAL, RunnerError, TargetKind, acquire_device_lease, find_adb,
        find_error_line, missing_markers, parse_single_adb_device, resolve_device_id, run_command, wait_until,
        write_log_file,
    },
};

const ANDROID_DEVICE_ID_ENV: &str = "ACACIA_ACCEPTANCE_ANDROID_DEVICE_ID";

const DEFAULT_EXPECTED_LOGS: [&str; 3] = ["starting Acacia project", "graphics backend:", "loaded startup node"];

const RUNTIME_ERROR_PATTERNS: [&str; 7] = [
    "acacia runtime failed",
    "graphics startup failed",
    "failed to mount runtime asset data",
    "failed to load project settings",
    "render graph execution failed",
    "render pipeline validation failed",
    "failed to present surface frame",
];

pub fn run(options: AndroidOptions) -> Result<(), RunnerError> {
    let adb = find_adb()?;
    let serial = resolve_device_id(
        options.device.as_deref(),
        ANDROID_DEVICE_ID_ENV,
        |key| std::env::var_os(key),
        || discover_adb_device(&adb),
    )?;
    let _lease = acquire_device_lease(
        TargetKind::Android,
        &serial,
        &options.package,
        Instant::now() + DEVICE_LEASE_TIMEOUT,
    )?;

    let mut session = AndroidSession {
        adb: adb.clone(),
        serial: serial.clone(),
        package: options.package.clone(),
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
        (Ok(observed), Ok(())) => {
            println!(
                "android-runner: verified {} on {serial} ({})",
                options.package, observed
            );
            Ok(())
        }
        (Err(error), _) => Err(error),
        (Ok(_), Err(cleanup_error)) => Err(cleanup_error),
    }
}

fn discover_adb_device(adb: &Path) -> Result<String, RunnerError> {
    let mut cmd = Command::new(adb);
    cmd.arg("devices");
    let output = run_command(&mut cmd, "adb devices", Instant::now() + CLEANUP_TIMEOUT)?;
    if !output.status.success() {
        return Err(RunnerError::DeviceRun(format!(
            "`adb devices` failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    parse_single_adb_device(&String::from_utf8_lossy(&output.stdout))
}

fn execute_session(
    session: &mut AndroidSession,
    options: &AndroidOptions,
    expected: &[String],
    deadline: Instant,
) -> Result<String, RunnerError> {
    clear_logcat(&session.adb, &session.serial, deadline)?;
    session.install_attempted = true;
    install_apk(&session.adb, &session.serial, &options.apk, deadline)?;
    session.install_succeeded = true;
    launch_activity(
        &session.adb,
        &session.serial,
        &options.package,
        &options.activity,
        deadline,
    )?;

    let mut last_logcat = String::new();
    let result = wait_until(deadline, POLL_INTERVAL, |poll_deadline| {
        let logcat = read_logcat(&session.adb, &session.serial, poll_deadline)?;
        last_logcat = logcat.clone();

        if let Some(failure) = detect_failure(&logcat, &options.package) {
            return Err(RunnerError::DeviceRun(format!(
                "exported Android app {} logged a fatal error ({failure}):\n{logcat}",
                options.package
            )));
        }

        let Some(pid) = query_pid(&session.adb, &session.serial, &options.package, poll_deadline)? else {
            let final_logcat = read_logcat(&session.adb, &session.serial, poll_deadline)?;
            last_logcat = final_logcat.clone();
            if let Some(failure) = detect_failure(&final_logcat, &options.package) {
                return Err(RunnerError::DeviceRun(format!(
                    "exported Android app {} crashed ({failure}):\n{final_logcat}",
                    options.package
                )));
            }
            let still_missing = missing_markers(&final_logcat, expected);
            if !still_missing.is_empty() {
                return Err(RunnerError::DeviceRun(format!(
                    "exported Android app {} exited before emitting expected logs ({}):\n{final_logcat}",
                    options.package,
                    still_missing.join(", ")
                )));
            }
            return Err(RunnerError::DeviceRun(format!(
                "exported Android app {} exited cleanly before liveness could be confirmed:\n{final_logcat}",
                options.package
            )));
        };
        if missing_markers(&logcat, expected).is_empty() {
            return Ok(ControlFlow::Break((logcat, pid)));
        }

        Ok(ControlFlow::Continue(()))
    });

    match result {
        Ok((logcat, pid)) => {
            if let Some(path) = options.log_out.as_deref() {
                write_log_file(path, &logcat)?;
            }
            let displayed = logcat.contains(&format!("Displayed {}/", options.package));
            Ok(format!("pid={pid}, activity_displayed={displayed}"))
        }
        Err(_) => {
            if let Some(path) = options.log_out.as_deref() {
                let _ = write_log_file(path, &last_logcat);
            }
            let missing = missing_markers(&last_logcat, expected);
            if !missing.is_empty() {
                return Err(RunnerError::DeviceRun(format!(
                    "timed out waiting for Android logs ({}) on {}:\n{last_logcat}",
                    missing.join(", "),
                    options.package
                )));
            }
            result.map(|(logcat, pid)| format!("pid={pid}, len={}", logcat.len()))
        }
    }
}

pub fn detect_failure<'a>(logcat: &'a str, package: &str) -> Option<&'a str> {
    if let Some(error_line) = find_error_line(logcat, &RUNTIME_ERROR_PATTERNS) {
        return Some(error_line);
    }
    let crash_owned =
        logcat.contains(package) || logcat.contains("libacacia_runtime") || logcat.contains("acacia_runtime");
    if !crash_owned {
        return None;
    }
    find_error_line(logcat, &["FATAL EXCEPTION", "Fatal signal", "SIGABRT", "SIGSEGV"])
}

fn adb_command(adb: &Path, serial: &str) -> Command {
    let mut cmd = Command::new(adb);
    cmd.arg("-s").arg(serial);
    cmd
}

fn clear_logcat(adb: &Path, serial: &str, deadline: Instant) -> Result<(), RunnerError> {
    let mut cmd = adb_command(adb, serial);
    cmd.args(["logcat", "-c"]);
    let output = run_command(&mut cmd, "adb logcat -c", deadline)?;
    if !output.status.success() {
        return Err(RunnerError::DeviceRun(format!(
            "`adb logcat -c` failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(())
}

fn install_apk(adb: &Path, serial: &str, apk: &Path, deadline: Instant) -> Result<(), RunnerError> {
    let mut cmd = adb_command(adb, serial);
    cmd.arg("install").arg("-r").arg(apk);
    let output = run_command(&mut cmd, "adb install", deadline)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(RunnerError::DeviceRun(format!(
            "`adb install -r {}` failed ({}):\n{}\n{}",
            apk.display(),
            output.status,
            stdout.trim(),
            stderr.trim()
        )));
    }
    Ok(())
}

fn launch_activity(
    adb: &Path,
    serial: &str,
    package: &str,
    activity: &str,
    deadline: Instant,
) -> Result<(), RunnerError> {
    let component = format!("{package}/{activity}");
    let mut cmd = adb_command(adb, serial);
    cmd.args(["shell", "am", "start", "-W", "-n", &component]);
    let output = run_command(&mut cmd, "adb shell am start", deadline)?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let failed = !output.status.success()
        || stdout.contains("Error:")
        || stdout.contains("Error type")
        || stderr.contains("Error:")
        || stderr.contains("Error type");
    if failed {
        return Err(RunnerError::DeviceRun(format!(
            "`adb shell am start -W -n {component}` failed ({}):\n{}\n{}",
            output.status,
            stdout.trim(),
            stderr.trim()
        )));
    }
    Ok(())
}

fn read_logcat(adb: &Path, serial: &str, deadline: Instant) -> Result<String, RunnerError> {
    let mut cmd = adb_command(adb, serial);
    cmd.args([
        "logcat",
        "-d",
        "-v",
        "brief",
        "acacia:V",
        "ActivityTaskManager:I",
        "AndroidRuntime:E",
        "libc:F",
        "DEBUG:F",
    ]);
    let output = run_command(&mut cmd, "adb logcat -d", deadline)?;
    if !output.status.success() {
        return Err(RunnerError::DeviceRun(format!(
            "`adb logcat -d` failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn query_pid(adb: &Path, serial: &str, package: &str, deadline: Instant) -> Result<Option<String>, RunnerError> {
    let mut cmd = adb_command(adb, serial);
    cmd.args(["shell", "pidof", package]);
    let output = run_command(&mut cmd, "adb shell pidof", deadline)?;
    if !output.status.success() {
        return Ok(None);
    }
    let pid = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    Ok((!pid.is_empty()).then_some(pid))
}

struct AndroidSession {
    adb: PathBuf,
    serial: String,
    package: String,
    install_attempted: bool,
    install_succeeded: bool,
    closed: bool,
}

impl AndroidSession {
    fn close(&mut self) -> Result<(), RunnerError> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        if !self.install_attempted {
            return Ok(());
        }
        let deadline = Instant::now() + CLEANUP_TIMEOUT;
        let mut stop = adb_command(&self.adb, &self.serial);
        stop.args(["shell", "am", "force-stop", &self.package]);
        let _ = run_command(&mut stop, "adb shell am force-stop", deadline);

        let mut uninstall = adb_command(&self.adb, &self.serial);
        uninstall.args(["uninstall", &self.package]);
        let result = run_command(&mut uninstall, "adb uninstall", deadline);
        match result {
            Ok(output) if output.status.success() => Ok(()),
            Ok(output) if !self.install_succeeded => {
                let _ = output;
                Ok(())
            }
            Ok(output) => Err(RunnerError::DeviceRun(format!(
                "`adb uninstall {}` failed ({}): {}",
                self.package,
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            ))),
            Err(error) if self.install_succeeded => Err(error),
            Err(_) => Ok(()),
        }
    }
}

impl Drop for AndroidSession {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[cfg(test)]
#[path = "tests/android/mod.rs"]
mod tests;

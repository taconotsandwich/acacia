use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    ops::ControlFlow,
    path::{Path, PathBuf},
    process::{Command, Output},
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

pub const DEVICE_LEASE_TIMEOUT: Duration = Duration::from_secs(120);
pub const CLEANUP_TIMEOUT: Duration = Duration::from_secs(30);
pub const POLL_INTERVAL: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TargetKind {
    Android,
    IosSimulator,
}

#[derive(Debug, Eq, PartialEq)]
pub enum RunnerError {
    Usage(String),
    DeviceRun(String),
}

impl From<RunnerError> for String {
    fn from(error: RunnerError) -> Self {
        match error {
            RunnerError::Usage(message) | RunnerError::DeviceRun(message) => message,
        }
    }
}

pub fn resolve_device_id(
    explicit: Option<&str>,
    env_name: &str,
    read_env: impl FnOnce(&str) -> Option<OsString>,
    discover: impl FnOnce() -> Result<String, RunnerError>,
) -> Result<String, RunnerError> {
    if let Some(device) = explicit {
        return Ok(device.to_owned());
    }
    if let Some(raw) = read_env(env_name) {
        let value = raw
            .into_string()
            .map_err(|_| RunnerError::DeviceRun(format!("{env_name} must be valid UTF-8")))?;
        if value.trim().is_empty() || value.chars().any(char::is_control) {
            return Err(RunnerError::DeviceRun(format!(
                "{env_name} must name a non-empty device identifier"
            )));
        }
        return Ok(value);
    }
    discover()
}

pub fn acquire_device_lease(
    target: TargetKind,
    device: &str,
    app_id: &str,
    deadline: Instant,
) -> Result<impl Drop + use<>, RunnerError> {
    let root = std::env::temp_dir().join("acacia-test-device-leases");
    let platform = match target {
        TargetKind::Android => "android",
        TargetKind::IosSimulator => "ios-simulator",
    };
    let device_key = device
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    fs::create_dir_all(&root).map_err(|error| {
        RunnerError::DeviceRun(format!("create device lease directory {}: {error}", root.display()))
    })?;
    let path = root.join(format!("{platform}-{device_key}.lock"));
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|error| RunnerError::DeviceRun(format!("open device lease {}: {error}", path.display())))?;
    acacia_process_supervisor::lock_file(
        file,
        &format!("reserve {platform} device {device} for {app_id}"),
        Some(deadline),
        &|| false,
    )
    .map_err(|error| RunnerError::DeviceRun(error.to_string()))
}

pub fn run_command(command: &mut Command, description: &str, deadline: Instant) -> Result<Output, RunnerError> {
    acacia_process_supervisor::run_captured(command, description, Some(deadline), &|| false, &[])
        .map_err(|error| RunnerError::DeviceRun(error.to_string()))
}

pub fn wait_until<T>(
    deadline: Instant,
    poll_interval: Duration,
    mut step: impl FnMut(Instant) -> Result<ControlFlow<T>, RunnerError>,
) -> Result<T, RunnerError> {
    loop {
        if let ControlFlow::Break(value) = step(deadline)? {
            return Ok(value);
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(RunnerError::DeviceRun("timed out waiting for target device".to_owned()));
        }
        thread::sleep(poll_interval.min(deadline - now));
    }
}

pub fn missing_markers<'a>(logs: &str, expected: &'a [String]) -> Vec<&'a str> {
    expected
        .iter()
        .filter(|marker| !logs.contains(marker.as_str()))
        .map(String::as_str)
        .collect()
}

pub fn find_error_line<'a>(logs: &'a str, patterns: &[&str]) -> Option<&'a str> {
    logs.lines()
        .find(|line| patterns.iter().any(|pattern| line.contains(pattern)))
}

pub fn write_log_file(path: &Path, contents: &str) -> Result<(), RunnerError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|error| RunnerError::DeviceRun(format!("create log directory {}: {error}", parent.display())))?;
    }
    fs::write(path, contents)
        .map_err(|error| RunnerError::DeviceRun(format!("write log output {}: {error}", path.display())))
}

pub fn find_executable(name: &str) -> Option<PathBuf> {
    let path_env = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_env) {
        let candidate = dir.join(executable_name(name));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn executable_name(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

pub fn find_adb() -> Result<PathBuf, RunnerError> {
    if let Some(path) = find_executable("adb") {
        return Ok(path);
    }
    for env_key in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Some(sdk) = std::env::var_os(env_key).filter(|value| !value.is_empty()) {
            let candidate = PathBuf::from(sdk).join("platform-tools").join(executable_name("adb"));
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    Err(RunnerError::DeviceRun(
        "could not find `adb` on PATH or under ANDROID_HOME/ANDROID_SDK_ROOT".to_owned(),
    ))
}

pub fn parse_single_adb_device(output: &str) -> Result<String, RunnerError> {
    let devices: Vec<&str> = output
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with("List of devices") || trimmed.starts_with('*') {
                return None;
            }
            let mut fields = trimmed.split_whitespace();
            let serial = fields.next()?;
            let state = fields.next()?;
            (state == "device").then_some(serial)
        })
        .collect();
    match devices.as_slice() {
        [single] => Ok((*single).to_owned()),
        [] => Err(RunnerError::DeviceRun(
            "no online Android devices reported by `adb devices`".to_owned(),
        )),
        many => Err(RunnerError::DeviceRun(format!(
            "multiple online Android devices ({}); pass --device or set ACACIA_ACCEPTANCE_ANDROID_DEVICE_ID",
            many.join(", ")
        ))),
    }
}

pub fn simulator_state(json_text: &str, target_udid: &str) -> Result<Option<String>, RunnerError> {
    let root: Value = serde_json::from_str(json_text)
        .map_err(|error| RunnerError::DeviceRun(format!("parse `simctl list` JSON: {error}")))?;
    let Some(runtimes) = root.get("devices").and_then(Value::as_object) else {
        return Err(RunnerError::DeviceRun(
            "`simctl list` JSON missing `devices` object".to_owned(),
        ));
    };
    for entries in runtimes.values() {
        let Some(list) = entries.as_array() else {
            continue;
        };
        for device in list {
            let udid = device.get("udid").and_then(Value::as_str);
            if udid != Some(target_udid) {
                continue;
            }
            if device.get("isAvailable").and_then(Value::as_bool) == Some(false) {
                return Err(RunnerError::DeviceRun(format!(
                    "iOS simulator {target_udid} is unavailable"
                )));
            }
            let state = device.get("state").and_then(Value::as_str).unwrap_or("Unknown");
            return Ok(Some(state.to_owned()));
        }
    }
    Ok(None)
}

pub fn parse_single_booted_simulator(json_text: &str) -> Result<String, RunnerError> {
    let root: Value = serde_json::from_str(json_text)
        .map_err(|error| RunnerError::DeviceRun(format!("parse `simctl list` JSON: {error}")))?;
    let Some(runtimes) = root.get("devices").and_then(Value::as_object) else {
        return Err(RunnerError::DeviceRun(
            "`simctl list` JSON missing `devices` object".to_owned(),
        ));
    };
    let mut booted = Vec::new();
    for entries in runtimes.values() {
        let Some(list) = entries.as_array() else {
            continue;
        };
        for device in list {
            let available = device.get("isAvailable").and_then(Value::as_bool).unwrap_or(true);
            let state = device.get("state").and_then(Value::as_str);
            let udid = device.get("udid").and_then(Value::as_str);
            if available
                && state == Some("Booted")
                && let Some(udid) = udid
            {
                booted.push(udid.to_owned());
            }
        }
    }
    match booted.as_slice() {
        [single] => Ok(single.clone()),
        [] => Err(RunnerError::DeviceRun(
            "no booted iOS simulator found; boot one or pass --device / ACACIA_ACCEPTANCE_IOS_DEVICE_ID".to_owned(),
        )),
        many => Err(RunnerError::DeviceRun(format!(
            "multiple booted iOS simulators ({}); pass --device or set ACACIA_ACCEPTANCE_IOS_DEVICE_ID",
            many.join(", ")
        ))),
    }
}

#[cfg(test)]
#[path = "tests/device/mod.rs"]
mod tests;

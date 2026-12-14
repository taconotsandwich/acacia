use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    time::Duration,
};

pub const DEFAULT_TIMEOUT_SECS: u64 = 60;
pub const DEFAULT_ANDROID_ACTIVITY: &str = "android.app.NativeActivity";

pub const USAGE: &str = "usage: acacia-target-device-runner <android|ios-sim> [options]
  android --apk <path> --package <id> [--activity <name>] [--device <serial>] \
[--timeout-secs <n>] [--log-out <path>] [--expect-log <text>]...
  ios-sim --app <path> --bundle-id <id> --app-name <name> [--device <udid>] \
[--timeout-secs <n>] [--log-out <path>] [--expect-log <text>]...";

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Command {
    Android(AndroidOptions),
    IosSim(IosSimOptions),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidOptions {
    pub apk: PathBuf,
    pub package: String,
    pub activity: String,
    pub device: Option<String>,
    pub timeout: Duration,
    pub log_out: Option<PathBuf>,
    pub expect_logs: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IosSimOptions {
    pub app: PathBuf,
    pub bundle_id: String,
    pub app_name: String,
    pub device: Option<String>,
    pub timeout: Duration,
    pub log_out: Option<PathBuf>,
    pub expect_logs: Vec<String>,
}

pub fn parse_args(arguments: Vec<OsString>) -> Result<Command, String> {
    let mut iter = arguments.into_iter();
    let Some(subcommand) = iter.next() else {
        return Err(USAGE.to_owned());
    };
    let rest: Vec<OsString> = iter.collect();
    match subcommand.to_str() {
        Some("android") => parse_android(rest).map(Command::Android),
        Some("ios-sim") => parse_ios_sim(rest).map(Command::IosSim),
        _ => Err(USAGE.to_owned()),
    }
}

fn parse_android(arguments: Vec<OsString>) -> Result<AndroidOptions, String> {
    let mut apk: Option<PathBuf> = None;
    let mut package: Option<String> = None;
    let mut activity = DEFAULT_ANDROID_ACTIVITY.to_owned();
    let mut device: Option<String> = None;
    let mut timeout_secs = DEFAULT_TIMEOUT_SECS;
    let mut log_out: Option<PathBuf> = None;
    let mut expect_logs = Vec::new();

    let mut iter = arguments.into_iter();
    while let Some(flag) = iter.next() {
        match flag.to_str() {
            Some("--apk") => apk = Some(PathBuf::from(next_value(&mut iter, "--apk")?)),
            Some("--package") => package = Some(next_string(&mut iter, "--package")?),
            Some("--activity") => activity = next_string(&mut iter, "--activity")?,
            Some("--device") => device = Some(next_string(&mut iter, "--device")?),
            Some("--timeout-secs") => timeout_secs = parse_timeout(&next_string(&mut iter, "--timeout-secs")?)?,
            Some("--log-out") => log_out = Some(PathBuf::from(next_value(&mut iter, "--log-out")?)),
            Some("--expect-log") => {
                let marker = next_string(&mut iter, "--expect-log")?;
                if marker.is_empty() {
                    return Err("--expect-log must not be empty".to_owned());
                }
                expect_logs.push(marker);
            }
            _ => return Err(USAGE.to_owned()),
        }
    }

    let apk = apk.ok_or_else(|| USAGE.to_owned())?;
    let package = package.ok_or_else(|| USAGE.to_owned())?;
    validate_file(&apk, "APK")?;
    validate_identifier(&package, "package")?;
    validate_nonempty_line(&activity, "activity")?;
    if let Some(ref serial) = device {
        validate_device_id(serial)?;
    }

    Ok(AndroidOptions {
        apk,
        package,
        activity,
        device,
        timeout: Duration::from_secs(timeout_secs),
        log_out,
        expect_logs,
    })
}

fn parse_ios_sim(arguments: Vec<OsString>) -> Result<IosSimOptions, String> {
    let mut app: Option<PathBuf> = None;
    let mut bundle_id: Option<String> = None;
    let mut app_name: Option<String> = None;
    let mut device: Option<String> = None;
    let mut timeout_secs = DEFAULT_TIMEOUT_SECS;
    let mut log_out: Option<PathBuf> = None;
    let mut expect_logs = Vec::new();

    let mut iter = arguments.into_iter();
    while let Some(flag) = iter.next() {
        match flag.to_str() {
            Some("--app") => app = Some(PathBuf::from(next_value(&mut iter, "--app")?)),
            Some("--bundle-id") => bundle_id = Some(next_string(&mut iter, "--bundle-id")?),
            Some("--app-name") => app_name = Some(next_string(&mut iter, "--app-name")?),
            Some("--device") => device = Some(next_string(&mut iter, "--device")?),
            Some("--timeout-secs") => timeout_secs = parse_timeout(&next_string(&mut iter, "--timeout-secs")?)?,
            Some("--log-out") => log_out = Some(PathBuf::from(next_value(&mut iter, "--log-out")?)),
            Some("--expect-log") => {
                let marker = next_string(&mut iter, "--expect-log")?;
                if marker.is_empty() {
                    return Err("--expect-log must not be empty".to_owned());
                }
                expect_logs.push(marker);
            }
            _ => return Err(USAGE.to_owned()),
        }
    }

    let app = app.ok_or_else(|| USAGE.to_owned())?;
    let bundle_id = bundle_id.ok_or_else(|| USAGE.to_owned())?;
    let app_name = app_name.ok_or_else(|| USAGE.to_owned())?;
    validate_app_bundle(&app)?;
    validate_identifier(&bundle_id, "bundle-id")?;
    validate_app_name(&app_name)?;
    if let Some(ref udid) = device {
        validate_device_id(udid)?;
    }

    Ok(IosSimOptions {
        app,
        bundle_id,
        app_name,
        device,
        timeout: Duration::from_secs(timeout_secs),
        log_out,
        expect_logs,
    })
}

fn next_value(iter: &mut impl Iterator<Item = OsString>, flag: &str) -> Result<OsString, String> {
    iter.next().ok_or_else(|| format!("{flag} requires a value"))
}

fn next_string(iter: &mut impl Iterator<Item = OsString>, flag: &str) -> Result<String, String> {
    let raw = next_value(iter, flag)?;
    raw.into_string()
        .map_err(|_| format!("{flag} value must be valid UTF-8"))
}

fn parse_timeout(value: &str) -> Result<u64, String> {
    let secs: u64 = value.parse().map_err(|_| format!("invalid --timeout-secs `{value}`"))?;
    if secs == 0 {
        return Err("--timeout-secs must be greater than zero".to_owned());
    }
    Ok(secs)
}

fn validate_file(path: &Path, label: &str) -> Result<(), String> {
    if !path.is_file() {
        return Err(format!("{label} file {} does not exist", path.display()));
    }
    Ok(())
}

fn validate_app_bundle(path: &Path) -> Result<(), String> {
    if !path.is_dir() || !path.join("Info.plist").is_file() {
        return Err(format!(
            "iOS app bundle {} must be a directory containing Info.plist",
            path.display()
        ));
    }
    Ok(())
}

fn validate_identifier(id: &str, label: &str) -> Result<(), String> {
    let valid = !id.is_empty()
        && id.contains('.')
        && !id.starts_with('.')
        && !id.ends_with('.')
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'));
    if !valid {
        return Err(format!("invalid {label} identifier `{id}`"));
    }
    Ok(())
}

fn validate_nonempty_line(value: &str, label: &str) -> Result<(), String> {
    if value.trim().is_empty() || value.chars().any(char::is_whitespace) || value.chars().any(char::is_control) {
        return Err(format!("invalid {label} value `{value}`"));
    }
    Ok(())
}

fn validate_app_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.chars().any(|ch| ch.is_control() || ch == '"') {
        return Err(format!("invalid app-name value `{name}`"));
    }
    Ok(())
}

pub fn validate_device_id(device: &str) -> Result<(), String> {
    if device.trim().is_empty() || device.chars().any(char::is_control) {
        return Err(format!("invalid device identifier `{device}`"));
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/cli/mod.rs"]
mod tests;

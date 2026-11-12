//! The browser the browser tests drive: Chrome for Testing at the version
//! `.config/dev-tools.toml` pins.
//!
//! Nothing here installs or searches for it. The host installs that build and
//! names its executable in [`PATH_ENV`]; [`chrome_for_testing`] holds the named
//! executable to the pin by asking it for its version, so a test never
//! measures some other browser.

#![forbid(unsafe_code)]

use std::{
    env,
    ffi::OsString,
    fmt,
    path::{self, Path, PathBuf},
    process::Command,
};

/// The variable naming the browser executable.
pub const PATH_ENV: &str = "ACACIA_CHROME_FOR_TESTING_PATH";

/// The flags every launch of the browser passes, so it keeps what it stores
/// in its own profile: without them, Chrome on macOS asks the user for the
/// "Chrome Safe Storage" keychain item, and on Linux it opens the desktop
/// keyring.
pub const CREDENTIAL_ISOLATION_ARGS: &[&str] = &["--use-mock-keychain", "--password-store=basic"];

/// The flags every launch of the browser passes, so WebGPU runs on the host's
/// GPU: without them, headless Chrome on Linux hands WebGPU its SwiftShader
/// fallback adapter, which a project's default software adapter policy
/// rejects.
#[cfg(target_os = "linux")]
pub const HARDWARE_WEBGPU_ARGS: &[&str] = &["--enable-features=Vulkan", "--use-angle=vulkan"];
#[cfg(not(target_os = "linux"))]
pub const HARDWARE_WEBGPU_ARGS: &[&str] = &[];

const PIN_KEY: &str = "chrome-for-testing";
const PINS: &str = include_str!("../../../.config/dev-tools.toml");

/// The pinned Chrome for Testing version.
pub fn version() -> &'static str {
    pin(PINS, PIN_KEY).unwrap_or_else(|| panic!(".config/dev-tools.toml has no `{PIN_KEY}` pin"))
}

/// The quoted value of a flat `key = "value"` line.
fn pin<'a>(pins: &'a str, key: &str) -> Option<&'a str> {
    pins.lines().find_map(|line| {
        let (name, value) = line.split_once('=')?;
        if name.trim() != key {
            return None;
        }
        value.trim().strip_prefix('"')?.strip_suffix('"')
    })
}

/// Why the pinned browser cannot be used here.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Missing {
    /// [`PATH_ENV`] is not set: this host has not installed the browser.
    NotConfigured,
    /// [`PATH_ENV`] is set but does not name the pinned browser. The text
    /// names the path and what it reported.
    Misconfigured(String),
}

impl fmt::Display for Missing {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let version = version();
        match self {
            Self::NotConfigured => write!(
                formatter,
                "{PATH_ENV} is not set; install Chrome for Testing {version} and set it to the \
                 browser executable"
            ),
            Self::Misconfigured(reason) => write!(
                formatter,
                "{PATH_ENV} does not name Chrome for Testing {version}: {reason}"
            ),
        }
    }
}

impl std::error::Error for Missing {}

/// The pinned browser named by `value`, a value of [`PATH_ENV`].
pub fn locate(value: Option<OsString>) -> Result<PathBuf, Missing> {
    locate_version(value, version())
}

/// [`locate`], holding the browser to `version`.
fn locate_version(value: Option<OsString>, version: &str) -> Result<PathBuf, Missing> {
    let value = value.ok_or(Missing::NotConfigured)?;
    if value.is_empty() {
        return Err(Missing::Misconfigured("the value is empty".to_owned()));
    }
    // Absolute, so a bare name is a file here rather than a PATH lookup.
    let path = path::absolute(&value).map_err(|error| {
        Missing::Misconfigured(format!("{}: {error}", Path::new(&value).display()))
    })?;
    if !path.is_file() {
        return Err(Missing::Misconfigured(format!(
            "{} is not a file",
            path.display()
        )));
    }
    let output = Command::new(&path)
        .arg("--version")
        .output()
        .map_err(|error| {
            Missing::Misconfigured(format!("{} could not be spawned: {error}", path.display()))
        })?;
    if !output.status.success() {
        return Err(Missing::Misconfigured(format!(
            "`{} --version` exited with {}: {:?}",
            path.display(),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let reported = String::from_utf8_lossy(&output.stdout);
    let expected = format!("Google Chrome for Testing {version}");
    if reported.trim() != expected {
        return Err(Missing::Misconfigured(format!(
            "`{} --version` reported {:?}, not {expected:?}",
            path.display(),
            reported.trim()
        )));
    }
    Ok(path)
}

/// The pinned browser [`PATH_ENV`] names on this host.
pub fn chrome_for_testing() -> Result<PathBuf, Missing> {
    locate(env::var_os(PATH_ENV))
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

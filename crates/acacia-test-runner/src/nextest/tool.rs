//! Resolution and exact-version verification for the Acacia-managed, pinned
//! `cargo-nextest` executable.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use acacia_paths::{
    AcaciaPaths,
    install::{InstallLayout, Tool},
};

/// Environment variable overriding the managed `cargo-nextest` executable path.
pub const NEXTEST_PATH_ENV: &str = "ACACIA_NEXTEST_PATH";

const NEXTEST_CONFIG: &str = include_str!("../../../../.config/nextest.toml");
const NEXTEST_PIN_KEY: &str = "nextest-version";

/// The `cargo-nextest` release version pinned in `.config/nextest.toml`.
pub fn pinned_version() -> &'static str {
    parse_pinned_version(NEXTEST_CONFIG)
        .unwrap_or_else(|| panic!(".config/nextest.toml has no `{NEXTEST_PIN_KEY}` pin"))
}

pub(crate) fn parse_pinned_version(config: &str) -> Option<&str> {
    config.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        if key.trim() != NEXTEST_PIN_KEY {
            return None;
        }
        value.trim().strip_prefix('"')?.strip_suffix('"')
    })
}

/// Host directory key for the managed nextest cache layout, matching the host
/// keys used by the pinned .NET SDK cache.
pub fn host_key() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "osx-arm64",
        ("macos", "x86_64") => "osx-x64",
        ("linux", "x86_64") => "linux-x64",
        ("linux", "aarch64") => "linux-arm64",
        ("windows", "x86_64") => "win-x64",
        ("windows", "aarch64") => "win-arm64",
        (os, arch) => panic!("unsupported host platform for cargo-nextest: {os}/{arch}"),
    }
}

/// Executable file name for `cargo-nextest` on this host.
pub const fn binary_name() -> &'static str {
    if cfg!(windows) {
        "cargo-nextest.exe"
    } else {
        "cargo-nextest"
    }
}

/// Managed cache location where Acacia stores the pinned `cargo-nextest` binary.
pub fn managed_binary_path(paths: &AcaciaPaths, version: &str) -> PathBuf {
    paths
        .cache_dir()
        .join("toolchains")
        .join("nextest")
        .join(version)
        .join(host_key())
        .join(binary_name())
}

/// A verified `cargo-nextest` executable matching Acacia's pinned release.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PinnedNextest {
    executable: PathBuf,
    version: String,
}

impl PinnedNextest {
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    pub fn version(&self) -> &str {
        &self.version
    }
}

/// Why the pinned `cargo-nextest` executable could not be resolved.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NextestToolError {
    /// An override or discovered binary exists but does not match the pin.
    Misconfigured(String),
    /// No binary matching the pinned release was found on this host.
    NotInstalled { version: String, managed_path: PathBuf },
}

impl std::fmt::Display for NextestToolError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Misconfigured(reason) => write!(
                formatter,
                "cargo-nextest does not match pinned version {}: {reason}",
                pinned_version()
            ),
            Self::NotInstalled { version, managed_path } => write!(
                formatter,
                "pinned cargo-nextest {version} is not installed (expected at {} or via {NEXTEST_PATH_ENV})",
                managed_path.display()
            ),
        }
    }
}

impl std::error::Error for NextestToolError {}

/// Resolve the pinned `cargo-nextest` executable for this host.
pub fn resolve(explicit_override: Option<&Path>) -> Result<PinnedNextest, NextestToolError> {
    let paths = AcaciaPaths::discover().ok();
    let sibling =
        InstallLayout::current().and_then(|layout| layout.tool(Tool::Cli).parent().map(|dir| dir.join(binary_name())));
    let cargo_bin = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(|home| PathBuf::from(home).join(".cargo"))
        })
        .map(|home| home.join("bin").join(binary_name()));
    let path_env = std::env::var_os("PATH");
    resolve_with(
        explicit_override,
        std::env::var_os(NEXTEST_PATH_ENV),
        paths.as_ref(),
        sibling.as_deref(),
        cargo_bin.as_deref(),
        path_env.as_deref(),
        pinned_version(),
    )
}

pub(crate) fn resolve_with(
    explicit_override: Option<&Path>,
    env_override: Option<OsString>,
    cache_paths: Option<&AcaciaPaths>,
    sibling_binary: Option<&Path>,
    cargo_bin: Option<&Path>,
    path_env: Option<&std::ffi::OsStr>,
    expected_version: &str,
) -> Result<PinnedNextest, NextestToolError> {
    if let Some(override_path) = explicit_override {
        return verify_binary(override_path, expected_version, "configured nextest override");
    }
    if let Some(env_value) = env_override
        && !env_value.is_empty()
    {
        return verify_binary(Path::new(&env_value), expected_version, NEXTEST_PATH_ENV);
    }

    let managed_path = cache_paths
        .map(|paths| managed_binary_path(paths, expected_version))
        .unwrap_or_else(|| {
            PathBuf::from("toolchains/nextest")
                .join(expected_version)
                .join(host_key())
                .join(binary_name())
        });
    if managed_path.is_file() {
        return verify_binary(&managed_path, expected_version, "managed nextest cache");
    }

    if let Some(sibling) = sibling_binary
        && sibling.is_file()
    {
        return verify_binary(sibling, expected_version, "bundled cargo-nextest");
    }

    let mut version_mismatch = None;
    if let Some(candidate) = cargo_bin
        && candidate.is_file()
    {
        match verify_binary(candidate, expected_version, "cargo bin cargo-nextest") {
            Ok(found) => return Ok(found),
            Err(NextestToolError::Misconfigured(detail)) => version_mismatch = Some(detail),
            Err(error) => return Err(error),
        }
    }

    if let Some(path_var) = path_env {
        for dir in std::env::split_paths(path_var) {
            let candidate = dir.join(binary_name());
            if !candidate.is_file() {
                continue;
            }
            match verify_binary(&candidate, expected_version, "PATH cargo-nextest") {
                Ok(found) => return Ok(found),
                Err(NextestToolError::Misconfigured(detail)) => {
                    if version_mismatch.is_none() {
                        version_mismatch = Some(detail);
                    }
                }
                Err(error) => return Err(error),
            }
        }
    }

    if let Some(detail) = version_mismatch {
        return Err(NextestToolError::Misconfigured(detail));
    }

    Err(NextestToolError::NotInstalled {
        version: expected_version.to_string(),
        managed_path,
    })
}

fn verify_binary(path: &Path, expected_version: &str, source: &str) -> Result<PinnedNextest, NextestToolError> {
    if !path.is_file() {
        return Err(NextestToolError::Misconfigured(format!(
            "{source} path {} does not exist or is not a file",
            path.display()
        )));
    }
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let output = Command::new(&canonical).arg("--version").output().map_err(|error| {
        NextestToolError::Misconfigured(format!("failed to run {} --version: {error}", canonical.display()))
    })?;
    if !output.status.success() {
        return Err(NextestToolError::Misconfigured(format!(
            "{} --version exited with {}: {}",
            canonical.display(),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let Some(reported) = parse_nextest_version(&stdout) else {
        return Err(NextestToolError::Misconfigured(format!(
            "{} --version reported unrecognized version output: {}",
            canonical.display(),
            stdout.trim()
        )));
    };
    if reported != expected_version {
        return Err(NextestToolError::Misconfigured(format!(
            "{} reported version {reported}, expected {expected_version}",
            canonical.display()
        )));
    }
    Ok(PinnedNextest {
        executable: canonical,
        version: reported.to_string(),
    })
}

/// Extract the release version from `cargo-nextest --version` output, e.g.
/// `cargo-nextest 0.9.151 (6b3f99457 2026-11-02)`.
pub(crate) fn parse_nextest_version(stdout: &str) -> Option<&str> {
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("cargo-nextest ") {
            let version = rest.split_whitespace().next()?;
            if !version.is_empty() {
                return Some(version);
            }
        }
        if let Some(rest) = trimmed.strip_prefix("release:") {
            let version = rest.trim();
            if !version.is_empty() {
                return Some(version);
            }
        }
    }
    None
}

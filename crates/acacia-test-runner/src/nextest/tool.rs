//! Resolution and exact-version verification for the Acacia-managed, pinned
//! `cargo-nextest` executable.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use acacia_paths::{
    AcaciaPaths,
    install::{InstallLayout, Tool},
};

use super::install::{self, InstallControl};

/// Environment variable overriding the managed `cargo-nextest` executable path.
pub const NEXTEST_PATH_ENV: &str = "ACACIA_NEXTEST_PATH";

const NEXTEST_CONFIG: &str = include_str!("../../../../.config/nextest.toml");
const DEV_TOOLS_CONFIG: &str = include_str!("../../../../.config/dev-tools.toml");
const NEXTEST_PIN_KEY: &str = "nextest-version";

/// The `cargo-nextest` release version pinned in `.config/nextest.toml`.
pub fn pinned_version() -> &'static str {
    parse_pinned_version(NEXTEST_CONFIG)
        .unwrap_or_else(|| panic!(".config/nextest.toml has no `{NEXTEST_PIN_KEY}` pin"))
}

fn parse_pinned_version(config: &str) -> Option<&str> {
    pin_value(config, NEXTEST_PIN_KEY)
}

fn pin_value<'a>(config: &'a str, expected_key: &str) -> Option<&'a str> {
    config.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        if key.trim() != expected_key {
            return None;
        }
        value.trim().strip_prefix('"')?.strip_suffix('"')
    })
}

pub(super) struct HostArchive {
    cache_key: &'static str,
    pub(super) url: String,
    pub(super) sha256: &'static str,
    pub(super) allow_loopback_http: bool,
}

impl HostArchive {
    fn current() -> Result<Self, NextestToolError> {
        Self::for_host(std::env::consts::OS, std::env::consts::ARCH)
    }

    fn for_host(os: &str, arch: &str) -> Result<Self, NextestToolError> {
        Self::from_pins(os, arch, DEV_TOOLS_CONFIG)
    }

    fn from_pins(os: &str, arch: &str, pins: &'static str) -> Result<Self, NextestToolError> {
        let (cache_key, target, pin_key) = match (os, arch) {
            ("macos", "aarch64") => ("osx-arm64", "universal-apple-darwin", "macos-universal"),
            ("macos", "x86_64") => ("osx-x64", "universal-apple-darwin", "macos-universal"),
            ("linux", "x86_64") => ("linux-x64", "x86_64-unknown-linux-musl", "linux-x64"),
            ("linux", "aarch64") => ("linux-arm64", "aarch64-unknown-linux-musl", "linux-arm64"),
            ("windows", "x86_64") => ("win-x64", "x86_64-pc-windows-msvc", "windows-x64"),
            ("windows", "aarch64") => ("win-arm64", "aarch64-pc-windows-msvc", "windows-arm64"),
            _ => {
                return Err(NextestToolError::UnsupportedHost {
                    os: os.to_owned(),
                    arch: arch.to_owned(),
                });
            }
        };
        let key = format!("cargo-nextest-{pin_key}-sha256");
        let sha256 = pin_value(pins, &key)
            .filter(|digest| {
                digest.len() == 64
                    && digest
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            })
            .ok_or_else(|| NextestToolError::Misconfigured(format!("invalid or missing {key} archive pin")))?;
        let release = format!("cargo-nextest-{}", pinned_version());
        let url =
            format!("https://github.com/nextest-rs/nextest/releases/download/{release}/{release}-{target}.tar.gz");
        Ok(Self {
            cache_key,
            url,
            sha256,
            allow_loopback_http: false,
        })
    }

    fn binary_path(&self, paths: &AcaciaPaths, version: &str) -> PathBuf {
        paths
            .cache_dir()
            .join("toolchains")
            .join("nextest")
            .join(version)
            .join(self.cache_key)
            .join(binary_name())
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
pub fn managed_binary_path(paths: &AcaciaPaths, version: &str) -> Result<PathBuf, NextestToolError> {
    Ok(HostArchive::current()?.binary_path(paths, version))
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
#[derive(Debug)]
pub enum NextestToolError {
    /// An explicit override or the embedded pin is invalid.
    Misconfigured(String),
    /// Running a candidate executable with `--version` failed before it exited.
    VersionProbe {
        binary: PathBuf,
        source: acacia_process_supervisor::ProcessRunError,
    },
    /// There is no managed archive for this host.
    UnsupportedHost { os: String, arch: String },
    /// The Acacia cache directory could not be located.
    CacheDirectoryUnavailable,
    /// A filesystem operation failed while preparing or publishing the managed binary.
    InstallIo { binary: PathBuf, source: std::io::Error },
    /// Acquiring the per-cache install lock failed.
    InstallLock {
        binary: PathBuf,
        source: acacia_process_supervisor::ProcessRunError,
    },
    /// Downloading the managed binary is disabled by `CARGO_NET_OFFLINE`.
    OfflineDownloadsDisabled { binary: PathBuf },
    /// Downloading or extracting the managed archive failed.
    InstallDownload {
        binary: PathBuf,
        source: acacia_download::DownloadError,
    },
    /// The extracted archive did not contain only the expected executable at its root.
    UnexpectedArchiveLayout { binary: PathBuf, expected_name: OsString },
    /// The caller canceled or its deadline elapsed.
    Interrupted(acacia_process_supervisor::ProcessRunError),
}

impl std::fmt::Display for NextestToolError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Misconfigured(reason) => write!(
                formatter,
                "could not resolve pinned cargo-nextest {}: {reason}",
                pinned_version()
            ),
            Self::VersionProbe { binary, source } => write!(
                formatter,
                "could not resolve pinned cargo-nextest {}: failed to run {} --version: {source}",
                pinned_version(),
                binary.display()
            ),
            Self::UnsupportedHost { os, arch } => write!(
                formatter,
                "no pinned cargo-nextest archive for {os}/{arch}; set {NEXTEST_PATH_ENV} to cargo-nextest {}",
                pinned_version()
            ),
            Self::CacheDirectoryUnavailable => write!(
                formatter,
                "could not install cargo-nextest {}: could not locate the Acacia cache directory \
                 (see ACACIA_HOME); set {NEXTEST_PATH_ENV} to use an existing copy",
                pinned_version()
            ),
            Self::InstallIo { binary, source } => write!(
                formatter,
                "could not install cargo-nextest {}: {}: {source}; \
                 set {NEXTEST_PATH_ENV} to use an existing copy",
                pinned_version(),
                binary.display()
            ),
            Self::InstallLock { binary, source } => write!(
                formatter,
                "could not install cargo-nextest {}: {}: {source}; \
                 set {NEXTEST_PATH_ENV} to use an existing copy",
                pinned_version(),
                binary.display()
            ),
            Self::OfflineDownloadsDisabled { binary } => write!(
                formatter,
                "could not install cargo-nextest {}: {}: downloads are disabled by CARGO_NET_OFFLINE; \
                 set {NEXTEST_PATH_ENV} to use an existing copy",
                pinned_version(),
                binary.display()
            ),
            Self::InstallDownload { binary, source } => write!(
                formatter,
                "could not install cargo-nextest {}: {}: {source}; \
                 set {NEXTEST_PATH_ENV} to use an existing copy",
                pinned_version(),
                binary.display()
            ),
            Self::UnexpectedArchiveLayout { binary, expected_name } => write!(
                formatter,
                "could not install cargo-nextest {}: {}: archive must contain only {} at its root; \
                 set {NEXTEST_PATH_ENV} to use an existing copy",
                pinned_version(),
                binary.display(),
                expected_name.to_string_lossy()
            ),
            Self::Interrupted(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for NextestToolError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::VersionProbe { source, .. } => Some(source),
            Self::InstallIo { source, .. } => Some(source),
            Self::InstallLock { source, .. } => Some(source),
            Self::InstallDownload { source, .. } => Some(source),
            Self::Interrupted(error) => Some(error),
            Self::Misconfigured(_)
            | Self::UnsupportedHost { .. }
            | Self::CacheDirectoryUnavailable
            | Self::OfflineDownloadsDisabled { .. }
            | Self::UnexpectedArchiveLayout { .. } => None,
        }
    }
}

/// Resolve the pinned `cargo-nextest` executable for this host, installing it on a cache miss.
pub fn resolve(explicit_override: Option<&Path>) -> Result<PinnedNextest, NextestToolError> {
    resolve_with_control(explicit_override, None, None)
}

pub(crate) fn resolve_with_control(
    explicit_override: Option<&Path>,
    deadline: Option<Instant>,
    canceled: Option<&Arc<AtomicBool>>,
) -> Result<PinnedNextest, NextestToolError> {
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
        ResolutionInputs {
            explicit_override,
            env_override: std::env::var_os(NEXTEST_PATH_ENV),
            cache_paths: paths.as_ref(),
            sibling: sibling.as_deref(),
            cargo_bin: cargo_bin.as_deref(),
            path_env: path_env.as_deref(),
            offline: std::env::var("CARGO_NET_OFFLINE").as_deref() == Ok("true"),
        },
        HostArchive::current(),
        &InstallControl { deadline, canceled },
    )
}

#[derive(Default)]
struct ResolutionInputs<'a> {
    explicit_override: Option<&'a Path>,
    env_override: Option<OsString>,
    cache_paths: Option<&'a AcaciaPaths>,
    sibling: Option<&'a Path>,
    cargo_bin: Option<&'a Path>,
    path_env: Option<&'a OsStr>,
    offline: bool,
}

fn resolve_with(
    inputs: ResolutionInputs<'_>,
    host: Result<HostArchive, NextestToolError>,
    control: &InstallControl<'_>,
) -> Result<PinnedNextest, NextestToolError> {
    if let Some(path) = inputs.explicit_override {
        return verify_binary(path, "configured nextest override", control);
    }
    if let Some(value) = inputs.env_override.filter(|value| !value.is_empty()) {
        return verify_binary(Path::new(&value), NEXTEST_PATH_ENV, control);
    }

    let managed_path = inputs
        .cache_paths
        .zip(host.as_ref().ok())
        .map(|(paths, host)| host.binary_path(paths, pinned_version()));
    let candidates = [
        (managed_path.as_deref(), "managed nextest cache"),
        (inputs.sibling, "bundled cargo-nextest"),
        (inputs.cargo_bin, "cargo bin cargo-nextest"),
    ];
    for (path, source) in candidates {
        if let Some(path) = path.filter(|path| path.is_file())
            && let Some(resolved) = valid_candidate(path, source, control)?
        {
            return Ok(resolved);
        }
    }
    if let Some(path_env) = inputs.path_env {
        for dir in std::env::split_paths(path_env) {
            let path = dir.join(binary_name());
            if path.is_file()
                && let Some(resolved) = valid_candidate(&path, "PATH cargo-nextest", control)?
            {
                return Ok(resolved);
            }
        }
    }

    let host = host?;
    let managed_path = managed_path.ok_or(NextestToolError::CacheDirectoryUnavailable)?;
    install::ensure(&managed_path, &host, inputs.offline, control)
}

pub(super) fn valid_candidate(
    path: &Path,
    source: &str,
    control: &InstallControl<'_>,
) -> Result<Option<PinnedNextest>, NextestToolError> {
    match verify_binary(path, source, control) {
        Ok(resolved) => Ok(Some(resolved)),
        Err(NextestToolError::Misconfigured(_) | NextestToolError::VersionProbe { .. }) => Ok(None),
        Err(error) => Err(error),
    }
}

pub(super) fn verify_binary(
    path: &Path,
    source: &str,
    control: &InstallControl<'_>,
) -> Result<PinnedNextest, NextestToolError> {
    let expected_version = pinned_version();
    if !path.is_file() {
        return Err(NextestToolError::Misconfigured(format!(
            "{source} path {} does not exist or is not a file",
            path.display()
        )));
    }
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let description = format!("run {} --version", canonical.display());
    let output = acacia_process_supervisor::run_captured(
        Command::new(&canonical).arg("--version"),
        &description,
        control.deadline,
        &|| control.canceled(),
    )
    .map_err(|source| {
        use acacia_process_supervisor::ProcessRunErrorKind;
        match source.kind {
            ProcessRunErrorKind::Canceled | ProcessRunErrorKind::Deadline => NextestToolError::Interrupted(source),
            _ => NextestToolError::VersionProbe {
                binary: canonical.clone(),
                source,
            },
        }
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

#[cfg(test)]
#[path = "../tests/nextest_tool.rs"]
mod tests;

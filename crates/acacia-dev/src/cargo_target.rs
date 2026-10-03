use std::{
    env,
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Command,
};

use crate::process::{run_captured_command, VERIFIER_HELPER_TIMEOUT};

const DEFAULT_TARGET_DIR: &str = "target";

pub(crate) fn cargo_target_dir(root: &Path) -> PathBuf {
    configured_target_dir(root, env::var_os("CARGO_TARGET_DIR").as_deref())
}

pub(crate) fn configured_target_dir(root: &Path, configured: Option<&OsStr>) -> PathBuf {
    match configured {
        Some(configured) => {
            let configured = PathBuf::from(configured);
            if configured.is_absolute() {
                configured
            } else {
                root.join(configured)
            }
        }
        None => root.join(DEFAULT_TARGET_DIR),
    }
}

/// Where cargo, running in `root`, puts the test executables it builds for the
/// host. A build for an explicit target, through `--target`,
/// `CARGO_BUILD_TARGET` or a `build.target` in any cargo config, puts them
/// under `<target_dir>/<triple>` instead, so their paths prove the host build.
#[derive(Clone, Copy)]
pub(crate) struct HostArtifactTree<'a> {
    pub(crate) root: &'a Path,
    pub(crate) target_dir: &'a Path,
}

impl HostArtifactTree<'_> {
    pub(crate) fn host_deps(self) -> PathBuf {
        host_test_deps(self.target_dir)
    }

    /// Whether an executable path as cargo announced it, relative to `root`
    /// or absolute, sits in `<target_dir>/debug/deps`.
    pub(crate) fn holds(self, announced: &str) -> bool {
        let executable = self.root.join(announced.replace('\\', "/"));
        executable.parent() == Some(self.host_deps().as_path())
    }
}

pub(crate) fn host_test_deps(target_dir: &Path) -> PathBuf {
    target_dir.join("debug").join("deps")
}

/// Test steps build for the host of the toolchain in `root`, which must be the
/// host this verifier was built for and models.
pub(crate) fn rustc_host_error(root: &Path) -> Option<String> {
    let rustc = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let mut command = Command::new(&rustc);
    command.current_dir(root).arg("-vV");
    let label = format!("`{} -vV`", rustc.to_string_lossy());
    match run_captured_command(&mut command, None, VERIFIER_HELPER_TIMEOUT) {
        Ok(output) if output.status.success() => rustc_host_mismatch(
            &String::from_utf8_lossy(&output.stdout),
            current_host_triple(),
        ),
        Ok(output) => Some(format!("{label} exited with {}", output.status)),
        Err(error) => Some(format!("run {label}: {error}")),
    }
}

fn rustc_host_mismatch(verbose_version: &str, verifier_host: Option<&str>) -> Option<String> {
    let host = verbose_version
        .lines()
        .find_map(|line| line.strip_prefix("host: "));
    match (host, verifier_host) {
        (Some(host), Some(verifier_host)) if host == verifier_host => None,
        (host, verifier_host) => Some(format!(
            "test steps build for rustc's host {}, but the verifier was built for {}",
            host.unwrap_or("<unreported>"),
            verifier_host.unwrap_or("an unmodeled host")
        )),
    }
}

pub(crate) const fn current_host_triple() -> Option<&'static str> {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        Some("aarch64-apple-darwin")
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
    {
        Some("x86_64-unknown-linux-gnu")
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64", target_env = "msvc"))]
    {
        Some("x86_64-pc-windows-msvc")
    }
    #[cfg(not(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"),
        all(target_os = "windows", target_arch = "x86_64", target_env = "msvc")
    )))]
    {
        None
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CargoTestTarget {
    Default,
    Lib,
    Bin(&'static str),
    IntegrationTest(&'static str),
    DocTests(&'static str),
}

impl CargoTestTarget {
    pub(crate) fn descriptor(self) -> String {
        match self {
            Self::Default => "default".to_string(),
            Self::Lib => "lib".to_string(),
            Self::Bin(name) => format!("bin:{name}"),
            Self::IntegrationTest(name) => format!("test:{name}"),
            Self::DocTests(name) => format!("doc-tests:{name}"),
        }
    }
}

#[cfg(test)]
#[path = "tests/cargo_target/mod.rs"]
mod tests;

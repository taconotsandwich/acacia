use std::{
    env,
    ffi::OsStr,
    path::{Path, PathBuf},
};

const DEFAULT_TARGET_DIR: &str = "target";

pub fn cargo_target_dir(root: &Path) -> PathBuf {
    configured_target_dir(root, env::var_os("CARGO_TARGET_DIR").as_deref())
}

pub fn configured_target_dir(root: &Path, configured: Option<&OsStr>) -> PathBuf {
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

pub const fn current_host_triple() -> Option<&'static str> {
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
    #[cfg(all(target_os = "windows", target_arch = "x86_64", target_env = "gnu"))]
    {
        Some("x86_64-pc-windows-gnu")
    }
    #[cfg(not(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"),
        all(target_os = "windows", target_arch = "x86_64", target_env = "msvc"),
        all(target_os = "windows", target_arch = "x86_64", target_env = "gnu")
    )))]
    {
        None
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CargoTestTarget {
    Lib,
    Bin(&'static str),
    IntegrationTest(&'static str),
    DocTests(&'static str),
}

#[cfg(test)]
#[path = "tests/cargo_target/mod.rs"]
mod tests;

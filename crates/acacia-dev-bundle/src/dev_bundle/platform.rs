use std::{env, fmt};

use crate::target_platform::{BundleTargetPlatform, TargetPlatform};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HostPlatformError {
    UnsupportedMacOsArch { arch: String },
    UnsupportedOs { os: String },
    UnsupportedLinuxDistro { id: String },
    LinuxTargetRequiresLinuxHost { target: &'static str },
    MacOsTargetRequiresAppleSilicon,
    UnsupportedTargetOnHost { target: &'static str },
}

impl fmt::Display for HostPlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedMacOsArch { arch } => write!(f, "macOS builds require Apple Silicon arm64, got {arch}"),
            Self::UnsupportedOs { os } => write!(
                f,
                "unsupported OS: {os}. Supported build hosts are Fedora, Ubuntu, SteamOS, and Apple Silicon macOS."
            ),
            Self::UnsupportedLinuxDistro { id } => {
                write!(
                    f,
                    "unsupported Linux distribution '{id}'; expected fedora, steamos, or ubuntu"
                )
            }
            Self::LinuxTargetRequiresLinuxHost { target } => write!(
                f,
                "target platform '{target}' is a Linux desktop bundle and must be built on a Linux host"
            ),
            Self::MacOsTargetRequiresAppleSilicon => {
                f.write_str("target platform 'macos' must be built on Apple Silicon macOS")
            }
            Self::UnsupportedTargetOnHost { target } => {
                write!(f, "target platform '{target}' is not supported on this host")
            }
        }
    }
}

impl std::error::Error for HostPlatformError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum HostPlatform {
    MacOs,
    Linux,
}

impl HostPlatform {
    pub(super) fn detect() -> Result<Self, HostPlatformError> {
        detect_host_platform(env::consts::OS, env::consts::ARCH)
    }

    pub(super) fn target(self, requested: Option<TargetPlatform>) -> Result<(TargetPlatform, bool), HostPlatformError> {
        let from_host = requested.is_none();
        let target = match requested {
            Some(target) => target,
            None => self.default_target()?,
        };
        self.validate_target(target)?;
        Ok((target, from_host))
    }

    pub(super) fn is_macos(self) -> bool {
        self == Self::MacOs
    }

    fn default_target(self) -> Result<TargetPlatform, HostPlatformError> {
        match self {
            Self::MacOs => Ok(TargetPlatform::MacOS),
            Self::Linux => {
                let os_release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
                detect_linux_target(&os_release)
            }
        }
    }

    fn validate_target(self, target: TargetPlatform) -> Result<(), HostPlatformError> {
        match (self, target) {
            (Self::MacOs, TargetPlatform::MacOS) => Ok(()),
            (Self::Linux, target) if target.is_linux() => Ok(()),
            (Self::MacOs, target) if target.is_linux() => {
                Err(HostPlatformError::LinuxTargetRequiresLinuxHost { target: target.id() })
            }
            (Self::Linux, TargetPlatform::MacOS) => Err(HostPlatformError::MacOsTargetRequiresAppleSilicon),
            _ => Err(HostPlatformError::UnsupportedTargetOnHost { target: target.id() }),
        }
    }
}

pub fn host_target_platform() -> Result<&'static str, HostPlatformError> {
    Ok(HostPlatform::detect()?.default_target()?.id())
}

fn detect_host_platform(os: &str, arch: &str) -> Result<HostPlatform, HostPlatformError> {
    match os {
        "macos" => {
            if arch != "aarch64" {
                return Err(HostPlatformError::UnsupportedMacOsArch { arch: arch.to_owned() });
            }
            Ok(HostPlatform::MacOs)
        }
        "linux" => Ok(HostPlatform::Linux),
        other => Err(HostPlatformError::UnsupportedOs { os: other.to_owned() }),
    }
}

fn detect_linux_target(os_release: &str) -> Result<TargetPlatform, HostPlatformError> {
    let id = os_release_value(os_release, "ID").unwrap_or_default();
    let id_like = os_release_value(os_release, "ID_LIKE").unwrap_or_default();
    let families = id
        .split_whitespace()
        .chain(id_like.split_whitespace())
        .collect::<Vec<_>>();
    let target = if families.iter().any(|value| matches!(*value, "steamos" | "holo")) {
        TargetPlatform::SteamOS
    } else if families
        .iter()
        .any(|value| matches!(*value, "fedora" | "rhel" | "centos"))
    {
        TargetPlatform::Fedora
    } else if families.iter().any(|value| matches!(*value, "ubuntu" | "debian")) {
        TargetPlatform::Ubuntu
    } else {
        return Err(HostPlatformError::UnsupportedLinuxDistro { id: id.to_owned() });
    };
    Ok(target)
}

fn os_release_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let (candidate, value) = line.split_once('=')?;
        if candidate.trim() != key {
            return None;
        }
        Some(value.trim().trim_matches(['\'', '"']))
    })
}

#[cfg(test)]
#[path = "../tests/dev_bundle/platform/mod.rs"]
mod tests;

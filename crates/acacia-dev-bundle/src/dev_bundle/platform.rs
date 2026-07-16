use std::env;

use super::options::DesktopTargetPlatform;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum HostPlatform {
    MacOs,
    Linux,
}

impl HostPlatform {
    pub(super) fn detect() -> Result<Self, String> {
        detect_host_platform(env::consts::OS, env::consts::ARCH)
    }

    pub(super) fn target(
        self,
        requested: Option<DesktopTargetPlatform>,
    ) -> Result<(DesktopTargetPlatform, bool), String> {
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

    fn default_target(self) -> Result<DesktopTargetPlatform, String> {
        match self {
            Self::MacOs => Ok(DesktopTargetPlatform::MacOs),
            Self::Linux => {
                let os_release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
                detect_linux_target(&os_release)
            }
        }
    }

    fn validate_target(self, target: DesktopTargetPlatform) -> Result<(), String> {
        match (self, target) {
            (Self::MacOs, DesktopTargetPlatform::MacOs) => Ok(()),
            (Self::Linux, target) if target.is_linux() => Ok(()),
            (Self::MacOs, target) if target.is_linux() => Err(format!(
                "target platform '{}' is a Linux desktop bundle and must be built on a Linux host",
                target.id()
            )),
            (Self::Linux, DesktopTargetPlatform::MacOs) => {
                Err("target platform 'macos' must be built on Apple Silicon macOS".to_string())
            }
            _ => Err(format!(
                "target platform '{}' is not supported on this host",
                target.id()
            )),
        }
    }
}

pub fn host_target_platform() -> Result<&'static str, String> {
    Ok(HostPlatform::detect()?.default_target()?.id())
}

fn detect_host_platform(os: &str, arch: &str) -> Result<HostPlatform, String> {
    match os {
        "macos" => {
            if arch != "aarch64" {
                return Err(format!(
                    "macOS builds require Apple Silicon arm64, got {arch}"
                ));
            }
            Ok(HostPlatform::MacOs)
        }
        "linux" => Ok(HostPlatform::Linux),
        other => Err(format!(
            "unsupported OS: {other}. Supported build hosts are Fedora, Ubuntu, SteamOS, and Apple Silicon macOS."
        )),
    }
}

fn detect_linux_target(os_release: &str) -> Result<DesktopTargetPlatform, String> {
    let id = os_release_value(os_release, "ID").unwrap_or_default();
    let id_like = os_release_value(os_release, "ID_LIKE").unwrap_or_default();
    let families = id
        .split_whitespace()
        .chain(id_like.split_whitespace())
        .collect::<Vec<_>>();
    let target = if families
        .iter()
        .any(|value| matches!(*value, "steamos" | "holo"))
    {
        DesktopTargetPlatform::SteamOs
    } else if families
        .iter()
        .any(|value| matches!(*value, "fedora" | "rhel" | "centos"))
    {
        DesktopTargetPlatform::Fedora
    } else if families
        .iter()
        .any(|value| matches!(*value, "ubuntu" | "debian"))
    {
        DesktopTargetPlatform::Ubuntu
    } else {
        return Err(format!(
            "unsupported Linux distribution '{id}'; expected fedora, steamos, or ubuntu"
        ));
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
mod tests {
    use super::*;

    #[test]
    fn macos_defaults_to_macos() {
        let host = detect_host_platform("macos", "aarch64").unwrap();

        assert_eq!(
            host.target(None).unwrap(),
            (DesktopTargetPlatform::MacOs, true)
        );
    }

    #[test]
    fn linux_distribution_detection_matches_install_policy() {
        let steamos = detect_linux_target("ID=holo\n").unwrap();
        let fedora = detect_linux_target("ID=rocky\nID_LIKE=\"rhel centos fedora\"\n").unwrap();
        let ubuntu = detect_linux_target("ID=linuxmint\nID_LIKE=\"ubuntu debian\"\n").unwrap();

        assert_eq!(steamos, DesktopTargetPlatform::SteamOs);
        assert_eq!(fedora, DesktopTargetPlatform::Fedora);
        assert_eq!(ubuntu, DesktopTargetPlatform::Ubuntu);
    }

    #[test]
    fn explicit_linux_target_overrides_detected_distribution() {
        let host = HostPlatform::Linux;

        assert_eq!(
            host.target(Some(DesktopTargetPlatform::Ubuntu)).unwrap(),
            (DesktopTargetPlatform::Ubuntu, false)
        );
    }

    #[test]
    fn cross_os_targets_are_rejected() {
        let err = HostPlatform::MacOs
            .target(Some(DesktopTargetPlatform::Ubuntu))
            .unwrap_err();
        assert!(err.contains("must be built on a Linux host"));

        let err = HostPlatform::Linux
            .target(Some(DesktopTargetPlatform::MacOs))
            .unwrap_err();
        assert!(err.contains("must be built on Apple Silicon macOS"));
    }

    #[test]
    fn unsupported_linux_distribution_is_clear() {
        let err = detect_linux_target("ID=arch\n").unwrap_err();

        assert!(err.contains("unsupported Linux distribution 'arch'"));
    }
}

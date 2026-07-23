use crate::resolution::ResolvedEnginePackages;

pub const PLATFORM_BUILD_PACKAGE: &str = "acacia-platform-build";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformBuildTargetSpec {
    pub token: &'static str,
    pub label: &'static str,
    pub package_id: &'static str,
    pub first_target: bool,
    pub run_supported: bool,
}

pub static PLATFORM_BUILD_TARGETS: &[PlatformBuildTargetSpec] = &[
    PlatformBuildTargetSpec {
        token: "macos",
        label: "macOS",
        package_id: "acacia-platform-macos",
        first_target: true,
        run_supported: false,
    },
    PlatformBuildTargetSpec {
        token: "steamos",
        label: "SteamOS",
        package_id: "acacia-platform-steamos",
        first_target: true,
        run_supported: false,
    },
    PlatformBuildTargetSpec {
        token: "fedora",
        label: "Fedora",
        package_id: "acacia-platform-fedora",
        first_target: true,
        run_supported: false,
    },
    PlatformBuildTargetSpec {
        token: "ubuntu",
        label: "Ubuntu",
        package_id: "acacia-platform-ubuntu",
        first_target: true,
        run_supported: false,
    },
    PlatformBuildTargetSpec {
        token: "windows",
        label: "Windows",
        package_id: "acacia-platform-windows",
        first_target: false,
        run_supported: false,
    },
    PlatformBuildTargetSpec {
        token: "linux",
        label: "General Linux",
        package_id: "acacia-platform-linux",
        first_target: false,
        run_supported: false,
    },
    PlatformBuildTargetSpec {
        token: "android",
        label: "Android",
        package_id: "acacia-platform-android",
        first_target: false,
        run_supported: true,
    },
    PlatformBuildTargetSpec {
        token: "ios",
        label: "iOS",
        package_id: "acacia-platform-ios",
        first_target: false,
        run_supported: false,
    },
    PlatformBuildTargetSpec {
        token: "ios-sim",
        label: "iOS Simulator",
        package_id: "acacia-platform-ios-sim",
        first_target: false,
        run_supported: true,
    },
    PlatformBuildTargetSpec {
        token: "web",
        label: "Web",
        package_id: "acacia-platform-web",
        first_target: false,
        run_supported: true,
    },
];

pub fn platform_build_targets() -> &'static [PlatformBuildTargetSpec] {
    PLATFORM_BUILD_TARGETS
}

/// The platform target package matching the machine this process runs on.
/// New-project templates seed this package so a fresh project targets the
/// host out of the box; profile data stays platform-neutral.
pub fn host_platform_package_id() -> &'static str {
    match std::env::consts::OS {
        "windows" => "acacia-platform-windows",
        "macos" => "acacia-platform-macos",
        "linux" => "acacia-platform-linux",
        unsupported => panic!("unsupported project host platform '{unsupported}'"),
    }
}

pub fn platform_build_target(token: &str) -> Option<&'static PlatformBuildTargetSpec> {
    PLATFORM_BUILD_TARGETS
        .iter()
        .find(|target| target.token == token)
}

pub fn enabled_platform_build_targets(
    packages: &ResolvedEnginePackages,
) -> Vec<&'static PlatformBuildTargetSpec> {
    if !packages.contains(PLATFORM_BUILD_PACKAGE) {
        return Vec::new();
    }
    PLATFORM_BUILD_TARGETS
        .iter()
        .filter(|target| packages.contains(target.package_id))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve_engine_packages;

    #[test]
    fn web_platform_is_package_gated_and_runnable() {
        let resolved = resolve_engine_packages(["acacia-platform-web"]).unwrap();
        let targets = enabled_platform_build_targets(&resolved);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].token, "web");
        assert_eq!(targets[0].package_id, "acacia-platform-web");
        assert!(targets[0].run_supported);
        assert!(resolved.contains(PLATFORM_BUILD_PACKAGE));
    }
}

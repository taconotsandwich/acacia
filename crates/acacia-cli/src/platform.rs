use std::str::FromStr;

use acacia_import::profile::{PlatformProfile, TextureFormatOverride};

#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error(
        "unknown target platform '{0}'. Valid targets: windows, linux, macos, android, ios, web"
    )]
    UnknownPlatform(String),

    #[error("unknown profile '{0}'. Valid profiles: dev, release")]
    UnknownProfile(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetPlatform {
    Windows,
    Linux,
    MacOS,
    Android,
    Ios,
    Web,
}

impl FromStr for TargetPlatform {
    type Err = PlatformError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "windows" | "win" => Ok(Self::Windows),
            "linux" => Ok(Self::Linux),
            "macos" | "osx" | "mac" => Ok(Self::MacOS),
            "android" => Ok(Self::Android),
            "ios" => Ok(Self::Ios),
            "web" | "wasm" => Ok(Self::Web),
            other => Err(PlatformError::UnknownPlatform(other.to_string())),
        }
    }
}

impl TargetPlatform {
    pub fn rust_target(&self) -> &'static str {
        match self {
            Self::Windows => "x86_64-pc-windows-msvc",
            Self::Linux => "x86_64-unknown-linux-gnu",
            Self::MacOS => "aarch64-apple-darwin",
            Self::Android => "aarch64-linux-android",
            Self::Ios => "aarch64-apple-ios",
            Self::Web => "wasm32-unknown-unknown",
        }
    }

    pub fn dotnet_rid(&self) -> &'static str {
        match self {
            Self::Windows => "win-x64",
            Self::Linux => "linux-x64",
            Self::MacOS => "osx-arm64",
            Self::Android => "linux-arm64",
            Self::Ios => "ios-arm64",
            Self::Web => "browser-wasm",
        }
    }

    pub fn is_web(&self) -> bool {
        matches!(self, Self::Web)
    }

    pub fn is_mobile(&self) -> bool {
        matches!(self, Self::Android | Self::Ios)
    }

    pub fn detect_host() -> Self {
        #[cfg(target_os = "macos")]
        {
            Self::MacOS
        }
        #[cfg(target_os = "linux")]
        {
            Self::Linux
        }
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
        {
            Self::Linux
        }
    }

    pub fn platform_profile(&self) -> PlatformProfile {
        match self {
            Self::Windows | Self::Linux | Self::MacOS => PlatformProfile {
                name: "desktop".to_string(),
                texture_format: TextureFormatOverride::Bc,
                max_texture_size: 4096,
            },
            Self::Android => PlatformProfile {
                name: "android".to_string(),
                texture_format: TextureFormatOverride::Astc,
                max_texture_size: 2048,
            },
            Self::Ios => PlatformProfile {
                name: "ios".to_string(),
                texture_format: TextureFormatOverride::Astc,
                max_texture_size: 4096,
            },
            Self::Web => PlatformProfile {
                name: "web".to_string(),
                texture_format: TextureFormatOverride::Etc2,
                max_texture_size: 2048,
            },
        }
    }

    pub fn as_str(&self) -> &'static str {
        self.rust_target()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildProfile {
    Dev,
    Release,
}

impl FromStr for BuildProfile {
    type Err = PlatformError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "dev" | "debug" => Ok(Self::Dev),
            "release" => Ok(Self::Release),
            other => Err(PlatformError::UnknownProfile(other.to_string())),
        }
    }
}

impl BuildProfile {
    pub fn uses_nativeaot(&self) -> bool {
        matches!(self, Self::Release)
    }

    pub fn cargo_profile(&self) -> &'static str {
        match self {
            Self::Dev => "dev",
            Self::Release => "release",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_all_valid_platforms() {
        assert_eq!(
            "windows".parse::<TargetPlatform>().unwrap(),
            TargetPlatform::Windows
        );
        assert_eq!(
            "linux".parse::<TargetPlatform>().unwrap(),
            TargetPlatform::Linux
        );
        assert_eq!(
            "macos".parse::<TargetPlatform>().unwrap(),
            TargetPlatform::MacOS
        );
        assert_eq!(
            "osx".parse::<TargetPlatform>().unwrap(),
            TargetPlatform::MacOS
        );
        assert_eq!(
            "android".parse::<TargetPlatform>().unwrap(),
            TargetPlatform::Android
        );
        assert_eq!(
            "ios".parse::<TargetPlatform>().unwrap(),
            TargetPlatform::Ios
        );
        assert_eq!(
            "web".parse::<TargetPlatform>().unwrap(),
            TargetPlatform::Web
        );
        assert_eq!(
            "wasm".parse::<TargetPlatform>().unwrap(),
            TargetPlatform::Web
        );
    }

    #[test]
    fn parse_case_insensitive() {
        assert_eq!(
            "Windows".parse::<TargetPlatform>().unwrap(),
            TargetPlatform::Windows
        );
        assert_eq!(
            "LINUX".parse::<TargetPlatform>().unwrap(),
            TargetPlatform::Linux
        );
    }

    #[test]
    fn unknown_target_errors_with_valid_list() {
        let err = "toaster".parse::<TargetPlatform>().unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("toaster"));
        assert!(msg.contains("Valid targets"));
    }

    #[test]
    fn detect_host_returns_valid_platform() {
        let host = TargetPlatform::detect_host();
        assert!(!host.rust_target().is_empty());
        assert!(!host.dotnet_rid().is_empty());
    }

    #[test]
    fn rust_target_mappings() {
        assert_eq!(
            TargetPlatform::Windows.rust_target(),
            "x86_64-pc-windows-msvc"
        );
        assert_eq!(
            TargetPlatform::Linux.rust_target(),
            "x86_64-unknown-linux-gnu"
        );
        assert_eq!(TargetPlatform::MacOS.rust_target(), "aarch64-apple-darwin");
        assert_eq!(TargetPlatform::Web.rust_target(), "wasm32-unknown-unknown");
    }

    #[test]
    fn dotnet_rid_mappings() {
        assert_eq!(TargetPlatform::Windows.dotnet_rid(), "win-x64");
        assert_eq!(TargetPlatform::Linux.dotnet_rid(), "linux-x64");
        assert_eq!(TargetPlatform::MacOS.dotnet_rid(), "osx-arm64");
        assert_eq!(TargetPlatform::Web.dotnet_rid(), "browser-wasm");
    }

    #[test]
    fn is_web() {
        assert!(TargetPlatform::Web.is_web());
        assert!(!TargetPlatform::Windows.is_web());
        assert!(!TargetPlatform::Linux.is_web());
    }

    #[test]
    fn profile_flags() {
        assert!(!BuildProfile::Dev.uses_nativeaot());
        assert!(BuildProfile::Release.uses_nativeaot());
        assert_eq!(BuildProfile::Dev.cargo_profile(), "dev");
        assert_eq!(BuildProfile::Release.cargo_profile(), "release");
    }

    #[test]
    fn parse_profiles() {
        assert_eq!("dev".parse::<BuildProfile>().unwrap(), BuildProfile::Dev);
        assert_eq!("debug".parse::<BuildProfile>().unwrap(), BuildProfile::Dev);
        assert_eq!(
            "release".parse::<BuildProfile>().unwrap(),
            BuildProfile::Release
        );
    }

    #[test]
    fn platform_profile_desktop() {
        let profile = TargetPlatform::Windows.platform_profile();
        assert_eq!(profile.name, "desktop");
        assert_eq!(profile.texture_format, TextureFormatOverride::Bc);
    }

    #[test]
    fn platform_profile_mobile() {
        let profile = TargetPlatform::Android.platform_profile();
        assert_eq!(profile.name, "android");
        assert_eq!(profile.texture_format, TextureFormatOverride::Astc);
    }

    #[test]
    fn platform_profile_web() {
        let profile = TargetPlatform::Web.platform_profile();
        assert_eq!(profile.name, "web");
        assert_eq!(profile.texture_format, TextureFormatOverride::Etc2);
    }
}

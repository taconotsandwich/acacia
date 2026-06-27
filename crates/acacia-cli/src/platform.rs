use std::str::FromStr;

use acacia_import::profile::{PlatformProfile, TextureFormatOverride};

#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error(
        "unknown target platform '{0}'. Valid targets: windows, linux, macos, steamos, fedora, ubuntu, android, ios, ios-sim, web"
    )]
    UnknownPlatform(String),

    #[error("unknown profile '{0}'. Valid profiles: dev, release")]
    UnknownProfile(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetPlatform {
    Windows,
    Linux,
    SteamOS,
    Fedora,
    Ubuntu,
    MacOS,
    Android,
    Ios,
    IosSimulator,
    Web,
}

impl FromStr for TargetPlatform {
    type Err = PlatformError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "windows" | "win" => Ok(Self::Windows),
            "linux" => Ok(Self::Linux),
            "steamos" | "steam-os" | "steamdeck" | "steam-deck" => Ok(Self::SteamOS),
            "fedora" => Ok(Self::Fedora),
            "ubuntu" => Ok(Self::Ubuntu),
            "macos" | "osx" | "mac" => Ok(Self::MacOS),
            "android" => Ok(Self::Android),
            "ios" => Ok(Self::Ios),
            "ios-sim" | "iossimulator" | "ios-simulator" => Ok(Self::IosSimulator),
            "web" | "browser" => Ok(Self::Web),
            other => Err(PlatformError::UnknownPlatform(other.to_string())),
        }
    }
}

impl TargetPlatform {
    pub fn rust_target(&self) -> &'static str {
        match self {
            // The GNU (MinGW-w64) ABI, not MSVC: it is the only Windows target
            // that cross-links from a Unix host (macOS/Linux) without the MSVC
            // toolchain. The MinGW linker is wired in `configure_runtime_build_env`.
            Self::Windows => "x86_64-pc-windows-gnu",
            Self::Linux | Self::SteamOS | Self::Fedora | Self::Ubuntu => {
                "x86_64-unknown-linux-gnu"
            }
            Self::MacOS => "aarch64-apple-darwin",
            Self::Android => "aarch64-linux-android",
            Self::Ios => "aarch64-apple-ios",
            Self::IosSimulator => "aarch64-apple-ios-sim",
            Self::Web => "wasm32-unknown-unknown",
        }
    }

    pub fn dotnet_rid(&self) -> &'static str {
        match self {
            Self::Windows => "win-x64",
            Self::Linux | Self::SteamOS | Self::Fedora | Self::Ubuntu => "linux-x64",
            Self::MacOS => "osx-arm64",
            // NativeAOT for Android uses the raw-bionic RID, NOT `android-arm64`
            // (a Mono/MAUI RID) or `linux-arm64` (glibc). `linux-bionic-arm64`
            // links against Android's bionic libc via the NDK clang and emits a
            // plain `.so` we dlopen from the Rust runtime.
            Self::Android => "linux-bionic-arm64",
            Self::Ios => "ios-arm64",
            Self::IosSimulator => "iossimulator-arm64",
            Self::Web => "browser-wasm",
        }
    }

    /// Platforms that must always compile C# through NativeAOT regardless of the
    /// build profile. Desktop dev builds use CoreCLR for fast iteration; a device
    /// target has no such fallback — Android ships no CoreCLR runtime, and iOS
    /// forbids JIT entirely, so its managed runtime is AOT-compiled and statically
    /// linked into the app.
    pub fn requires_nativeaot(&self) -> bool {
        matches!(self, Self::Android | Self::Ios | Self::IosSimulator)
    }

    pub fn is_mobile(&self) -> bool {
        matches!(self, Self::Android | Self::Ios | Self::IosSimulator)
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
            Self::SteamOS => PlatformProfile {
                name: "steamos".to_string(),
                texture_format: TextureFormatOverride::Bc,
                max_texture_size: 4096,
            },
            Self::Fedora => PlatformProfile {
                name: "fedora".to_string(),
                texture_format: TextureFormatOverride::Bc,
                max_texture_size: 4096,
            },
            Self::Ubuntu => PlatformProfile {
                name: "ubuntu".to_string(),
                texture_format: TextureFormatOverride::Bc,
                max_texture_size: 4096,
            },
            Self::Android => PlatformProfile {
                name: "android".to_string(),
                texture_format: TextureFormatOverride::Astc,
                max_texture_size: 2048,
            },
            Self::Ios | Self::IosSimulator => PlatformProfile {
                name: "ios".to_string(),
                texture_format: TextureFormatOverride::Astc,
                max_texture_size: 4096,
            },
            Self::Web => PlatformProfile {
                name: "web".to_string(),
                texture_format: TextureFormatOverride::Etc2,
                max_texture_size: 4096,
            },
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Web => "web",
            Self::SteamOS => "steamos",
            Self::Fedora => "fedora",
            Self::Ubuntu => "ubuntu",
            _ => self.rust_target(),
        }
    }

    pub fn package_token(&self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::SteamOS => "steamos",
            Self::Fedora => "fedora",
            Self::Ubuntu => "ubuntu",
            Self::MacOS => "macos",
            Self::Android => "android",
            Self::Ios => "ios",
            Self::IosSimulator => "ios-sim",
            Self::Web => "web",
        }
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
            "steamos".parse::<TargetPlatform>().unwrap(),
            TargetPlatform::SteamOS
        );
        assert_eq!(
            "fedora".parse::<TargetPlatform>().unwrap(),
            TargetPlatform::Fedora
        );
        assert_eq!(
            "ubuntu".parse::<TargetPlatform>().unwrap(),
            TargetPlatform::Ubuntu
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
            "ios-sim".parse::<TargetPlatform>().unwrap(),
            TargetPlatform::IosSimulator
        );
        assert_eq!(
            "iossimulator".parse::<TargetPlatform>().unwrap(),
            TargetPlatform::IosSimulator
        );
        assert_eq!(
            "web".parse::<TargetPlatform>().unwrap(),
            TargetPlatform::Web
        );
        assert_eq!(
            "browser".parse::<TargetPlatform>().unwrap(),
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
            "x86_64-pc-windows-gnu"
        );
        assert_eq!(
            TargetPlatform::Linux.rust_target(),
            "x86_64-unknown-linux-gnu"
        );
        assert_eq!(
            TargetPlatform::SteamOS.rust_target(),
            "x86_64-unknown-linux-gnu"
        );
        assert_eq!(
            TargetPlatform::Fedora.rust_target(),
            "x86_64-unknown-linux-gnu"
        );
        assert_eq!(
            TargetPlatform::Ubuntu.rust_target(),
            "x86_64-unknown-linux-gnu"
        );
        assert_eq!(TargetPlatform::MacOS.rust_target(), "aarch64-apple-darwin");
        assert_eq!(TargetPlatform::Ios.rust_target(), "aarch64-apple-ios");
        assert_eq!(
            TargetPlatform::IosSimulator.rust_target(),
            "aarch64-apple-ios-sim"
        );
        assert_eq!(TargetPlatform::Web.rust_target(), "wasm32-unknown-unknown");
    }

    #[test]
    fn dotnet_rid_mappings() {
        assert_eq!(TargetPlatform::Windows.dotnet_rid(), "win-x64");
        assert_eq!(TargetPlatform::Linux.dotnet_rid(), "linux-x64");
        assert_eq!(TargetPlatform::SteamOS.dotnet_rid(), "linux-x64");
        assert_eq!(TargetPlatform::Fedora.dotnet_rid(), "linux-x64");
        assert_eq!(TargetPlatform::Ubuntu.dotnet_rid(), "linux-x64");
        assert_eq!(TargetPlatform::MacOS.dotnet_rid(), "osx-arm64");
        assert_eq!(TargetPlatform::Android.dotnet_rid(), "linux-bionic-arm64");
        assert_eq!(TargetPlatform::Ios.dotnet_rid(), "ios-arm64");
        assert_eq!(
            TargetPlatform::IosSimulator.dotnet_rid(),
            "iossimulator-arm64"
        );
        assert_eq!(TargetPlatform::Web.dotnet_rid(), "browser-wasm");
    }

    #[test]
    fn device_targets_require_nativeaot() {
        assert!(TargetPlatform::Android.requires_nativeaot());
        assert!(TargetPlatform::Ios.requires_nativeaot());
        assert!(TargetPlatform::IosSimulator.requires_nativeaot());
        assert!(!TargetPlatform::MacOS.requires_nativeaot());
        assert!(!TargetPlatform::Web.requires_nativeaot());
    }

    #[test]
    fn profile_flags() {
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
        assert_eq!(TargetPlatform::SteamOS.platform_profile().name, "steamos");
        assert_eq!(TargetPlatform::Fedora.platform_profile().name, "fedora");
        assert_eq!(TargetPlatform::Ubuntu.platform_profile().name, "ubuntu");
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

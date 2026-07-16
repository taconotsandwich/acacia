use std::str::FromStr;

use acacia_import::profile::{PlatformProfile, TextureFormatOverride};

#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error(
        "unknown target platform '{0}'. Valid targets: windows, linux, macos, steamos, fedora, ubuntu, android, ios, ios-sim, web"
    )]
    UnknownPlatform(String),

    #[error("unknown profile '{0}'. Valid profiles: dev, release, dist")]
    UnknownProfile(String),

    #[error("unknown scripting runtime '{0}'. Valid runtimes: coreclr, nativeaot")]
    UnknownScriptingRuntime(String),

    #[error(
        "NativeAOT scripting for target '{target}' cannot be cross-compiled from a '{host}' host: \
         the ILC AOT compiler emits native code for the host OS only. Build on a matching host, \
         or set [scripting] runtime = \"coreclr\"."
    )]
    CrossOsNativeAot { host: String, target: String },

    #[error(
        "web scripting is produced by its own managed pipeline and has no host runtime mode; \
         resolve_managed_host_mode must not be called for the web target"
    )]
    WebHasNoHostMode,

    #[error(
        "--managed-mode is not valid for target '{target}': its managed scripting runtime is \
         fixed. Web scripting is produced by its own managed pipeline, and iOS/Android are \
         always NativeAOT-compiled. Drop --managed-mode, or build a desktop release/dist \
         target to choose the runtime."
    )]
    ManagedModeTargetFixed { target: String },

    #[error(
        "--managed-mode {requested} is not valid with the dev profile: dev builds always host \
         CoreCLR (JIT) for fast iteration, so the managed runtime is not selectable. \
         Use --profile release or dist to choose the runtime."
    )]
    ManagedModeDevProfile { requested: String },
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
            // Keep one Windows ABI for native and cross builds. The GNU linker
            // can export the complete main-program FFI and arbitrary static
            // plugin symbols; MSVC needs a generated .def inventory first.
            Self::Windows => "x86_64-pc-windows-gnu",
            Self::Linux | Self::SteamOS | Self::Fedora | Self::Ubuntu => "x86_64-unknown-linux-gnu",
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

    /// Coarse OS family used to gate host-only cross-compilation. NativeAOT
    /// (ILC) emits native code for the host operating system only, so a desktop
    /// AOT publish requires the host and target to share an OS family.
    /// Architecture is deliberately excluded: this only answers "same OS?".
    fn os_family(&self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Linux | Self::SteamOS | Self::Fedora | Self::Ubuntu => "linux",
            Self::MacOS | Self::Ios | Self::IosSimulator => "darwin",
            Self::Android => "android",
            Self::Web => "web",
        }
    }

    pub fn is_mobile(&self) -> bool {
        matches!(self, Self::Android | Self::Ios | Self::IosSimulator)
    }

    pub fn supports_server_build(&self) -> bool {
        matches!(
            self,
            Self::Windows | Self::Linux | Self::SteamOS | Self::Fedora | Self::Ubuntu | Self::MacOS
        )
    }

    pub fn architecture(&self) -> &'static str {
        self.rust_target()
            .split('-')
            .next()
            .expect("Rust target triples always start with an architecture")
    }

    pub fn is_native_host(&self) -> bool {
        self.matches_host_identity(Self::detect_host(), std::env::consts::ARCH)
    }

    pub fn detect_native_host() -> Option<Self> {
        let host = Self::detect_host();
        host.is_native_host().then_some(host)
    }

    fn matches_host_identity(&self, host_platform: Self, host_arch: &str) -> bool {
        let platform_matches = match host_platform {
            Self::Windows => *self == Self::Windows,
            Self::MacOS => *self == Self::MacOS,
            Self::Linux | Self::SteamOS | Self::Fedora | Self::Ubuntu => matches!(
                self,
                Self::Linux | Self::SteamOS | Self::Fedora | Self::Ubuntu
            ),
            Self::Android | Self::Ios | Self::IosSimulator | Self::Web => false,
        };
        platform_matches && self.architecture() == host_arch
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
                texture_format: TextureFormatOverride::Original,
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
    /// Size-tuned shipping profile. Behaves exactly like `Release` throughout
    /// the build (self-contained CoreCLR publish, static native-plugin linking,
    /// no debug catalog) and differs only in the cargo profile it selects, which
    /// maps to the `[profile.dist]` size overrides in the workspace Cargo.toml.
    Dist,
}

impl FromStr for BuildProfile {
    type Err = PlatformError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "dev" | "debug" => Ok(Self::Dev),
            "release" => Ok(Self::Release),
            "dist" => Ok(Self::Dist),
            other => Err(PlatformError::UnknownProfile(other.to_string())),
        }
    }
}

impl BuildProfile {
    pub fn cargo_profile(&self) -> &'static str {
        match self {
            Self::Dev => "dev",
            Self::Release => "release",
            Self::Dist => "dist",
        }
    }
}

/// The managed-runtime selection requested by `[scripting].runtime` in
/// `acacia.toml`. Parsed and validated separately from resolution so an unknown
/// value fails loudly (naming the offender) instead of falling back silently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManagedRuntimeRequest {
    CoreClr,
    NativeAot,
}

impl FromStr for ManagedRuntimeRequest {
    type Err = PlatformError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "coreclr" | "core-clr" | "clr" => Ok(Self::CoreClr),
            "nativeaot" | "native-aot" | "aot" => Ok(Self::NativeAot),
            other => Err(PlatformError::UnknownScriptingRuntime(other.to_string())),
        }
    }
}

impl ManagedRuntimeRequest {
    /// Canonical lowercase token for the runtime, as accepted by `--managed-mode`
    /// and `[scripting].runtime`. Used in diagnostics that echo the request back.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::CoreClr => "coreclr",
            Self::NativeAot => "nativeaot",
        }
    }
}

/// How the compiled C# is hosted at runtime, as resolved from the target,
/// profile, and requested runtime. `CoreClr` covers both the framework-dependent
/// dev build and the self-contained ReadyToRun release publish; `NativeAot` is
/// the ILC-compiled shared library (desktop/Android) or static archive (iOS).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManagedHostMode {
    CoreClr,
    NativeAot,
}

/// Resolve which managed runtime hosts the compiled C# for a `target`/`profile`,
/// honoring the `requested` `[scripting].runtime` where it applies.
///
/// Matrix:
/// - Device targets (Android/iOS): always `NativeAot` — no CoreCLR/JIT exists
///   there. `requested` and `profile` are ignored.
/// - Web: rejected — web scripting is produced by its own managed pipeline and
///   must not be routed through this resolver.
/// - Desktop + `Dev`: always `CoreClr` for fast iteration, regardless of
///   `requested`.
/// - Desktop + `Release`/`Dist`: honor `requested`; the default when unset is
///   `CoreClr`, so NativeAOT is strictly opt-in (defaulting to AOT would
///   silently break cross-OS builds).
/// - NativeAOT requested for a desktop target whose OS differs from `host`:
///   rejected (ILC cannot cross-compile across OSes). CoreCLR cross-OS builds
///   are unaffected and stay allowed.
pub fn resolve_managed_host_mode(
    target: TargetPlatform,
    profile: BuildProfile,
    requested: Option<ManagedRuntimeRequest>,
    host: TargetPlatform,
) -> Result<ManagedHostMode, PlatformError> {
    if target == TargetPlatform::Web {
        return Err(PlatformError::WebHasNoHostMode);
    }
    if target.requires_nativeaot() {
        return Ok(ManagedHostMode::NativeAot);
    }
    if profile == BuildProfile::Dev {
        return Ok(ManagedHostMode::CoreClr);
    }
    match requested.unwrap_or(ManagedRuntimeRequest::CoreClr) {
        ManagedRuntimeRequest::CoreClr => Ok(ManagedHostMode::CoreClr),
        ManagedRuntimeRequest::NativeAot => {
            if target.os_family() != host.os_family() {
                return Err(PlatformError::CrossOsNativeAot {
                    host: host.package_token().to_string(),
                    target: target.package_token().to_string(),
                });
            }
            Ok(ManagedHostMode::NativeAot)
        }
    }
}

/// Reject an explicit `--managed-mode` CLI override in any context where the
/// managed runtime is not actually a choice, so the flag never silently does
/// nothing. The runtime is only selectable for desktop (non-device)
/// release/dist builds — everywhere else it is forced:
/// - Web: produced by its own managed pipeline.
/// - Device targets (Android/iOS): unconditionally NativeAOT.
/// - The dev profile: always CoreCLR (JIT) for fast iteration.
///
/// Both override values are rejected in these forced contexts, for honesty and
/// symmetry: a flag that cannot change the outcome is an error, not a no-op.
/// Callers pass the override only when the user actually set `--managed-mode`;
/// the manifest `[scripting].runtime` value is never routed through here (it
/// keeps its existing, silently-ignored-where-inapplicable behavior).
pub fn validate_managed_mode_override(
    target: TargetPlatform,
    profile: BuildProfile,
    requested: ManagedRuntimeRequest,
) -> Result<(), PlatformError> {
    if target == TargetPlatform::Web || target.requires_nativeaot() {
        return Err(PlatformError::ManagedModeTargetFixed {
            target: target.package_token().to_string(),
        });
    }
    if profile == BuildProfile::Dev {
        return Err(PlatformError::ManagedModeDevProfile {
            requested: requested.as_str().to_string(),
        });
    }
    Ok(())
}

/// Fold the CLI `--managed-mode` override together with the manifest
/// `[scripting].runtime` value into the single `requested` runtime handed to
/// [`resolve_managed_host_mode`]. Precedence is CLI flag > manifest > default:
/// an override wins outright, and the manifest string is consulted (and parsed,
/// failing loudly on an unknown value that names the offender) only when no
/// override is present. Returning `None` lets the resolver apply its own
/// default, so this never forks the runtime decision.
pub fn resolve_requested_runtime(
    cli_override: Option<ManagedRuntimeRequest>,
    manifest_runtime: Option<&str>,
) -> Result<Option<ManagedRuntimeRequest>, PlatformError> {
    if let Some(mode) = cli_override {
        return Ok(Some(mode));
    }
    manifest_runtime
        .map(ManagedRuntimeRequest::from_str)
        .transpose()
}

#[cfg(test)]
#[path = "platform_managed_host_tests.rs"]
mod managed_host_tests;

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
    fn server_builds_are_limited_to_desktop_targets() {
        for target in [
            TargetPlatform::Windows,
            TargetPlatform::Linux,
            TargetPlatform::SteamOS,
            TargetPlatform::Fedora,
            TargetPlatform::Ubuntu,
            TargetPlatform::MacOS,
        ] {
            assert!(target.supports_server_build());
        }
        for target in [
            TargetPlatform::Android,
            TargetPlatform::Ios,
            TargetPlatform::IosSimulator,
            TargetPlatform::Web,
        ] {
            assert!(!target.supports_server_build());
        }
    }

    #[test]
    fn native_host_identity_requires_platform_and_architecture() {
        assert!(TargetPlatform::Linux.matches_host_identity(TargetPlatform::Linux, "x86_64"));
        assert!(TargetPlatform::Ubuntu.matches_host_identity(TargetPlatform::Linux, "x86_64"));
        assert!(!TargetPlatform::Linux.matches_host_identity(TargetPlatform::Linux, "aarch64"));
        assert!(TargetPlatform::MacOS.matches_host_identity(TargetPlatform::MacOS, "aarch64"));
        assert!(!TargetPlatform::MacOS.matches_host_identity(TargetPlatform::MacOS, "x86_64"));
        assert!(!TargetPlatform::Windows.matches_host_identity(TargetPlatform::Linux, "x86_64"));
    }

    #[test]
    fn native_host_detection_matches_compiling_architecture() {
        let platform = TargetPlatform::detect_host();
        let expected = (platform.architecture() == std::env::consts::ARCH).then_some(platform);
        assert_eq!(TargetPlatform::detect_native_host(), expected);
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
    fn windows_target_uses_one_gnu_abi_for_native_and_cross_builds() {
        assert_eq!(
            TargetPlatform::Windows.rust_target(),
            "x86_64-pc-windows-gnu"
        );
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
        assert_eq!(BuildProfile::Dist.cargo_profile(), "dist");
    }

    #[test]
    fn parse_profiles() {
        assert_eq!("dev".parse::<BuildProfile>().unwrap(), BuildProfile::Dev);
        assert_eq!("debug".parse::<BuildProfile>().unwrap(), BuildProfile::Dev);
        assert_eq!(
            "release".parse::<BuildProfile>().unwrap(),
            BuildProfile::Release
        );
        assert_eq!("dist".parse::<BuildProfile>().unwrap(), BuildProfile::Dist);
        assert_eq!("DIST".parse::<BuildProfile>().unwrap(), BuildProfile::Dist);
    }

    #[test]
    fn dist_profile_matches_release_except_cargo_profile() {
        // Dist is a distinct shipping profile whose only observable difference
        // from Release is the cargo profile string it selects (which routes the
        // Rust build to the size-tuned `[profile.dist]` overrides). Every other
        // profile-driven decision in the build treats Dist exactly like Release.
        assert_eq!(BuildProfile::Dist.cargo_profile(), "dist");
        assert_ne!(
            BuildProfile::Dist.cargo_profile(),
            BuildProfile::Release.cargo_profile()
        );
        assert_ne!(BuildProfile::Dist, BuildProfile::Dev);
        assert_ne!(BuildProfile::Dist, BuildProfile::Release);
    }

    #[test]
    fn unknown_profile_lists_dist() {
        let err = "profileo".parse::<BuildProfile>().unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("dist"));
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
        assert_eq!(profile.texture_format, TextureFormatOverride::Original);
    }
}

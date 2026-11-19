use std::str::FromStr;

use acacia_asset::ImportTarget;
use acacia_project::manifest::ProjectKind;

mod resolved_target;
pub use resolved_target::ResolvedBuildTarget;

/// Oldest iOS the generated project and its native dependencies target. The
/// window scene sizes its window from `UIWindowSceneGeometry.coordinateSpace`,
/// which iOS 26 added.
pub(crate) const IOS_DEPLOYMENT_TARGET: &str = "26.0";

#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error(
        "unknown target platform '{0}'. Valid targets: windows, linux, macos, steamos, fedora, ubuntu, android, ios, ios-sim, web, bare"
    )]
    UnknownPlatform(String),

    #[error("unknown profile '{0}'. Valid profiles: dev, release")]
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
         always NativeAOT-compiled. Drop --managed-mode, or build a desktop release \
         target to choose the runtime."
    )]
    ManagedModeTargetFixed { target: String },

    #[error(
        "--managed-mode {requested} is not valid with the dev profile: dev builds always host \
         CoreCLR (JIT) for fast iteration, so the managed runtime is not selectable. \
         Use --profile release to choose the runtime."
    )]
    ManagedModeDevProfile { requested: String },

    #[error("target '{target}' does not support managed scripting")]
    ManagedScriptingUnsupported { target: String },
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
    Bare,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GraphicsBackend {
    Wgpu,
    Metal,
    Ash,
}

impl FromStr for TargetPlatform {
    type Err = PlatformError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "windows" => Ok(Self::Windows),
            "linux" => Ok(Self::Linux),
            "steamos" => Ok(Self::SteamOS),
            "fedora" => Ok(Self::Fedora),
            "ubuntu" => Ok(Self::Ubuntu),
            "macos" => Ok(Self::MacOS),
            "android" => Ok(Self::Android),
            "ios" => Ok(Self::Ios),
            "ios-sim" => Ok(Self::IosSimulator),
            "web" => Ok(Self::Web),
            "bare" => Ok(Self::Bare),
            other => Err(PlatformError::UnknownPlatform(other.to_string())),
        }
    }
}

impl TargetPlatform {
    pub(crate) const fn graphics_backend(self) -> GraphicsBackend {
        match self {
            Self::MacOS => GraphicsBackend::Metal,
            // Native Vulkan is the player default on desktop Linux and Windows;
            // `acacia-gpu` only links wgpu there behind an opt-in feature, so the
            // AOT shader packer must bake SPIR-V (not WGSL) for these targets.
            Self::Windows | Self::Linux | Self::SteamOS | Self::Fedora | Self::Ubuntu => {
                GraphicsBackend::Ash
            }
            Self::Android | Self::Ios | Self::IosSimulator | Self::Web | Self::Bare => {
                GraphicsBackend::Wgpu
            }
        }
    }

    /// Every backend a project of `kind` links for this target. A player links
    /// exactly its target's backend; a desktop tool also links wgpu next to
    /// the native one, so whoever launches it can choose either.
    pub(crate) fn linked_graphics_backends(self, kind: ProjectKind) -> Vec<GraphicsBackend> {
        let native = self.graphics_backend();
        match (kind, native) {
            (ProjectKind::Tool, GraphicsBackend::Metal | GraphicsBackend::Ash) => {
                vec![native, GraphicsBackend::Wgpu]
            }
            _ => vec![native],
        }
    }

    pub fn fixed_rust_target(&self) -> Option<&'static str> {
        Some(match self {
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
            Self::Bare => return None,
        })
    }

    pub fn dotnet_rid(&self) -> Option<&'static str> {
        Some(match self {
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
            Self::Bare => return None,
        })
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
            Self::Bare => "none",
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

    pub fn fixed_architecture(&self) -> Option<&'static str> {
        self.fixed_rust_target().map(|target| {
            target
                .split('-')
                .next()
                .expect("Rust target triples always start with an architecture")
        })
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
            Self::Android | Self::Ios | Self::IosSimulator | Self::Web | Self::Bare => false,
        };
        platform_matches && self.fixed_architecture() == Some(host_arch)
    }

    pub fn detect_host() -> Self {
        match ImportTarget::editor().platform() {
            "windows" => Self::Windows,
            "linux" => Self::Linux,
            "macos" => Self::MacOS,
            unsupported => {
                panic!("unsupported native build host '{unsupported}'")
            }
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Web => "web",
            Self::Bare => "bare",
            Self::SteamOS => "steamos",
            Self::Fedora => "fedora",
            Self::Ubuntu => "ubuntu",
            _ => self
                .fixed_rust_target()
                .expect("fixed build platforms have a Rust target triple"),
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
            Self::Bare => "bare",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildProfile {
    Dev,
    /// The single shipping profile: size-tuned by default, with its cargo
    /// knobs configurable through `[build.release]` in the project's
    /// acacia.toml.
    Release,
}

impl FromStr for BuildProfile {
    type Err = PlatformError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "dev" => Ok(Self::Dev),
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
        match s {
            "coreclr" => Ok(Self::CoreClr),
            "nativeaot" => Ok(Self::NativeAot),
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
/// - Desktop + `Release`: honor `requested`; the default when unset is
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
/// release builds — everywhere else it is forced:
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
#[path = "tests/platform/managed_host_tests/mod.rs"]
mod managed_host_tests;

#[cfg(test)]
#[path = "tests/platform/mod.rs"]
mod tests;

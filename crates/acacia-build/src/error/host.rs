use std::path::PathBuf;
use std::process::ExitStatus;

use acacia_app::settings::SettingsDecodeError;
use acacia_pkg::manifest::PackageNameError;
use acacia_script_fields::ScriptReferenceRegistryError;

use super::BuildError;

/// Host graph, embedded/no_std runtime compilation, native plugins, build options, and cross-toolchain failures.
#[derive(Debug, thiserror::Error)]
pub enum HostBuildError {
    #[error("Cargo path is not UTF-8: {path:?}")]
    NonUtf8CargoPath { path: PathBuf },

    #[error("failed to resolve generated host graph with cargo tree:\n{stderr}")]
    CargoTreeNonZeroExit { status: ExitStatus, stderr: String },

    #[error("failed to resolve {description} with cargo metadata:\n{stderr}")]
    CargoMetadataNonZeroExit {
        description: String,
        status: ExitStatus,
        stderr: String,
    },

    #[error("cargo metadata returned invalid JSON for {description}: {source}")]
    InvalidCargoMetadataJson {
        description: String,
        #[source]
        source: serde_json::Error,
    },

    #[error("cargo metadata did not resolve package '{package}' from {manifest_path}")]
    UnresolvedCargoPackage { package: String, manifest_path: String },

    #[error("cargo metadata returned no resolve graph")]
    MissingCargoResolveGraph,

    #[error("cargo metadata resolve graph has unknown package '{package_id}'")]
    UnknownResolvePackage { package_id: String },

    #[error("cargo tree returned malformed generated host graph line {line}")]
    MalformedCargoTreeLine { line: usize },

    #[error("tool projects require a desktop std host")]
    ToolRequiresDesktopStdHost,

    #[error("generated host graph for a {profile} build contains forbidden runtime widening: {forbidden}")]
    ForbiddenRuntimeWidening { profile: &'static str, forbidden: String },

    #[error("target '{target}' does not support dedicated server builds")]
    ServerBuildUnsupported { target: &'static str },

    #[error("native plugin feature selection names undeclared plugin '{key}'")]
    UndeclaredNativePluginFeature { key: String },

    #[error(
        "plugin '{key}' provides importers; select its features in the project manifest so asset imports and runtime \
         builds use the same graph"
    )]
    ImporterPluginFeatureOverride { key: String },

    #[error("plugin '{key}' ships a built library, which has no features to select")]
    LibraryPluginHasNoFeatures { key: String },

    #[error("target platform '{target}' requires engine package '{package}'")]
    TargetRequiresEnginePackage {
        target: &'static str,
        package: &'static str,
    },

    #[error(
        "engine package 'acacia-video' supports native desktop builds only; target '{target}' is unsupported: {detail}"
    )]
    VideoUnsupportedTarget { target: &'static str, detail: &'static str },

    #[error("AOT and managed-mode choices cannot be combined")]
    AotAndManagedModeCombined,

    #[error("Target '{target}' requires AOT; it cannot be disabled")]
    TargetRequiresAot { target: &'static str },

    #[error("AOT {aot} is incompatible with target '{target}' and profile '{profile}'")]
    AotIncompatible {
        aot: bool,
        target: &'static str,
        profile: &'static str,
    },

    #[error(
        "host profile '{host_profile}' requires panic = \"abort\" in [profile.{cargo_profile}] \
         of the project's Cargo.toml"
    )]
    NoStdPanicMustAbort {
        host_profile: String,
        cargo_profile: &'static str,
    },

    #[error(
        "`optimize_for_size = true` requires `build_std = true`; enable `build_std` or disable \
         standard-library size optimization"
    )]
    OptimizeForSizeRequiresBuildStd,

    #[error(
        "`audio_web_worklet = true` requires `build_std = true` and a nightly Rust toolchain with rust-src, \
         and this build uses the {}. Web audio selects `build_std = true` automatically and defaults to \
         `toolchain = \"nightly\"`; a `[build.release]` toolchain override must also support unstable \
         flags. Install the toolchain and its sources with \
         `rustup toolchain install nightly --component rust-src`.{}",
        format_selected_toolchain(toolchain.as_deref()),
        format_probe_detail(probe_error.as_deref())
    )]
    WebWorkletNightlyRequired {
        toolchain: Option<String>,
        #[source]
        probe_error: Option<Box<BuildError>>,
    },

    #[error(
        "`build_std = true` requires the {} to accept `-Z` flags.{} Install a nightly toolchain with \
         `rustup toolchain install nightly` and its standard-library sources with \
         `rustup component add rust-src --toolchain nightly`, then set `toolchain = \"nightly\"` in \
         `[build.release]` to point this build at it",
        format_selected_toolchain(toolchain.as_deref()),
        format_probe_detail(probe_error.as_deref())
    )]
    BuildStdRequiresUnstableRustc {
        toolchain: Option<String>,
        #[source]
        probe_error: Option<Box<BuildError>>,
    },

    #[error("Linux window builds require build.features.linux_x11 or build.features.linux_wayland")]
    LinuxWindowBackendRequired,

    #[error("packaged Player test entry is not available for {target}")]
    PlayerTestEntryUnavailable { target: &'static str },

    #[error("Player tests require a standard-library application host")]
    PlayerTestsRequireStdHost,

    #[error("Player test build did not produce {}", path.display())]
    MissingPlayerTestExecutable { path: PathBuf },

    #[error("invalid package dependency name '{name}': {source}")]
    InvalidPackageDependencyName {
        name: String,
        #[source]
        source: PackageNameError,
    },

    #[error("dependency '{name}' must specify exactly one of `git`, `path`, or `registry`")]
    AmbiguousDependencySource { name: String },

    #[error("dependency '{name}' has `registry = false`; omit `registry` or set it to true")]
    DependencyRegistryFalse { name: String },

    #[error("registry dependency '{name}' requires a `version` field")]
    RegistryDependencyMissingVersion { name: String },

    #[error("registry dependency '{name}' has invalid `version`: {source}")]
    InvalidRegistryVersion {
        name: String,
        #[source]
        source: semver::Error,
    },

    #[error("git dependency '{name}' requires exactly one of `tag`, `branch`, or `rev`")]
    AmbiguousGitDependencySelector { name: String },

    #[error("git dependency '{name}' requires `tag`, `branch`, or `rev`")]
    MissingGitDependencySelector { name: String },

    #[error("dependency '{name}' must specify `git`, `path`, or `registry`")]
    MissingDependencySource { name: String },

    #[error("dependency '{name}' {field} must not be empty")]
    EmptyDependencyField { name: String, field: &'static str },

    #[error("dependency '{name}' {owner} cannot include {field}")]
    DisallowedDependencyField {
        name: String,
        owner: &'static str,
        field: &'static str,
    },

    #[error("invalid engine version '{version}': {source}")]
    InvalidEngineVersion {
        version: String,
        #[source]
        source: semver::Error,
    },

    #[error("persistence protection requires secret_key_env")]
    PersistenceProtectionRequiresSecretKeyEnv,

    #[error(
        "persistence {setting} '{value}' needs the acacia-persistence engine package, which this build does \
         not compile"
    )]
    PersistencePackageNotCompiled { setting: &'static str, value: String },

    #[error("failed to parse settings {}: {source}", path.display())]
    ParseAuthoredSettings {
        path: PathBuf,
        #[source]
        source: SettingsDecodeError,
    },

    #[error("unknown software adapter policy 'allow' in runtime manifest")]
    SoftwareAdapterAllowNotPermitted,

    #[error("embedded host cargo build failed ({status}): {stderr}{note}")]
    EmbeddedHostCargoBuildNonZeroExit {
        status: ExitStatus,
        stderr: String,
        note: String,
    },

    #[error(
        "host profile '{host_profile}' is no-std and cannot link engine package '{package}'{}; \
         no_std hosts ship nodes, settings and Rust scripts only",
        format_enabled_by(enabled_by)
    )]
    NoStdUnsupportedEnginePackage {
        host_profile: String,
        package: String,
        enabled_by: Vec<String>,
    },

    #[error("no no_std host renderer exists for '{target}'")]
    NoStdHostRendererUnavailable { target: &'static str },

    #[error("failed to run no_std host cargo build: {0}")]
    NoStdHostCargoBuildSpawn(#[source] std::io::Error),

    #[error("no_std host cargo build failed ({status})")]
    NoStdHostCargoBuildNonZeroExit { status: ExitStatus },

    #[error("bare host artifact not found at {}", path.display())]
    MissingBareHostArtifact { path: PathBuf },

    #[error("web target does not support native plugin libraries")]
    WebNativePluginsUnsupported,

    #[error(
        "release native plugins require the native desktop host target; '{target}' cannot use the embedded \
         host cargo graph"
    )]
    ReleaseNativePluginsRequireDesktopHost { target: &'static str },

    #[error(
        "native plugin '{key}': {} [lib].crate-type must include 'cdylib' for a dev/editor build",
        manifest.display()
    )]
    NativePluginMissingCdylib { key: String, manifest: PathBuf },

    #[error("native plugin '{key}' failed to build ({status}): {stderr}")]
    NativePluginBuildNonZeroExit {
        key: String,
        status: ExitStatus,
        stderr: String,
    },

    #[error("native plugin '{key}': {source}")]
    StageNativePlugin {
        key: String,
        #[source]
        source: Box<BuildError>,
    },

    #[error(
        "native plugin '{key}' ships a built library, which {target_triple} cannot load: plugins for it are \
         linked into the player"
    )]
    LinkedTargetRejectsPrebuiltPlugin { key: String, target_triple: String },

    #[error("Rust scripting products are not supported on web because they require one native plugin host")]
    WebRustScriptingUnsupported,

    #[error(
        "Rust scripting requires at least one script-bearing native plugin, but the resolved {graph} graph \
         contains {count}"
    )]
    RustScriptingRequiresScriptPlugin { graph: &'static str, count: usize },

    #[error(
        "the resolved {graph} graph contains {count} script-bearing native plugin(s), but the \
         'acacia-script-rs' engine package is not enabled"
    )]
    ScriptPluginsRequireEnginePackage { graph: &'static str, count: usize },

    #[error("native Rust-script plugin '{plugin}' conflicts with another selected script host: {source}")]
    NativePluginScriptMetadataConflict {
        plugin: String,
        #[source]
        source: ScriptReferenceRegistryError,
    },

    #[error("native plugin artifact not found at {}", path.display())]
    MissingNativePluginArtifact { path: PathBuf },

    #[error(
        "failed to snapshot native plugin artifact {} -> {}: {source}",
        source_path.display(),
        destination.display()
    )]
    SnapshotNativePluginArtifact {
        source_path: PathBuf,
        destination: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("web target does not build native plugin dylibs")]
    WebNativePluginDylibUnsupported,

    #[error("project script inspection failed to build ({status}): {stderr}")]
    ProjectScriptInspectionNonZeroExit { status: ExitStatus, stderr: String },

    #[error("invalid project script manifest: {0}")]
    ParseProjectScriptManifest(#[source] serde_json::Error),

    #[error("serialize runtime build receipt: {0}")]
    SerializeRuntimeBuildReceipt(#[source] toml::ser::Error),

    #[error("host runtime artifact not found at {}", path.display())]
    MissingHostRuntimeArtifact { path: PathBuf },

    #[error("no no_std host staging exists for '{target}'")]
    NoStdHostStagingUnavailable { target: &'static str },

    #[error("bare host C header not found at {}", path.display())]
    MissingBareHostHeader { path: PathBuf },

    #[error("linked output has no parent directory: {}", path.display())]
    LinkedOutputMissingParent { path: PathBuf },

    #[error("failed to install linked output ({install}) and restore the previous output: {restore}")]
    InstallAndRestoreLinkedOutput {
        #[source]
        install: std::io::Error,
        restore: std::io::Error,
    },

    #[error("wasm runtime artifact not found in {}", dir.display())]
    MissingWasmRuntimeArtifact { dir: PathBuf },

    #[error("runtime artifact for {target} not found in {}", dir.display())]
    MissingRuntimeArtifact { target: &'static str, dir: PathBuf },

    #[error("runtime script metadata must stage {first} and {second} together")]
    IncompleteRuntimeScriptMetadata { first: &'static str, second: &'static str },

    #[error("runtime executable is not a regular file: {}", path.display())]
    RuntimeExecutableNotRegularFile { path: PathBuf },

    #[error(
        "Linux cross-build requires a GNU x86_64 toolchain: neither `{primary}` nor `{fallback}` was found. \
         On macOS, install it with `brew tap messense/macos-cross-toolchains` followed by \
         `brew install messense/macos-cross-toolchains/x86_64-unknown-linux-gnu`."
    )]
    MissingLinuxCrossTool { primary: String, fallback: String },

    #[error(
        "Android build requires the Android NDK. Set ANDROID_NDK_HOME, or install an NDK into the Android SDK \
         (ANDROID_HOME, the default SDK directory, or the SDK whose adb is on PATH)."
    )]
    MissingAndroidNdk,

    #[error("Android NDK at {} does not contain an LLVM prebuilt toolchain", ndk.display())]
    AndroidNdkMissingLlvmToolchain { ndk: PathBuf },

    #[error("Android NDK is missing {}", path.display())]
    AndroidNdkMissingTool { path: PathBuf },
}

fn format_probe_detail(error: Option<&BuildError>) -> String {
    error
        .map(|error| format!(" The `rustc -Z help` probe failed to run: {error}."))
        .unwrap_or_default()
}

fn format_selected_toolchain(toolchain: Option<&str>) -> String {
    toolchain
        .map(|toolchain| format!("configured toolchain `{toolchain}`"))
        .unwrap_or_else(|| "inherited repository toolchain".to_string())
}

fn format_enabled_by(roots: &[String]) -> String {
    if roots.is_empty() {
        String::new()
    } else {
        let quoted = roots
            .iter()
            .map(|root| format!("'{root}'"))
            .collect::<Vec<_>>()
            .join(", ");
        format!(" (enabled by {quoted} in [engine.packages])")
    }
}

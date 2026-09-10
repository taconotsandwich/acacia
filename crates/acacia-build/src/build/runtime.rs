use std::{
    collections::HashSet,
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
};

use acacia_engine_packages::{
    runtime_cargo_features_for_package, server_runtime_cargo_features_for_package,
    ResolvedEnginePackages,
};
use acacia_project::manifest::{
    BuildFeaturesSection, BuildReleaseSection, PackCompression, TracingLevel,
};

use crate::platform::{BuildProfile, TargetPlatform};

use super::{
    cargo_jobs::append_explicit_jobs,
    node_capabilities::{node_reference_cargo_feature, PackedNodeCapabilities},
    release_profile::{
        apply_release_rustflags, cargo_uses_host_default_layout, release_build_std_env,
        release_profile_cargo_env,
    },
    runtime_toolchain::configure_runtime_build_env,
    workspace_root, BuildContext, CliError,
};

pub(super) const RUNTIME_BUILD_RECEIPT: &str = "runtime-build.toml";
pub(super) const RUNTIME_BUILD_RECEIPT_VERSION: u32 = 2;

#[derive(Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RuntimeBuildReceipt {
    pub(super) engine_identity: acacia_engine_identity::EngineBuildIdentity,
    pub(super) version: u32,
    pub(super) package: String,
    pub(super) subcommand: String,
    pub(super) locked: bool,
    pub(super) default_features: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) cargo_features: Option<String>,
}

pub(super) fn step_compile_runtime(
    ctx: &mut BuildContext,
    shader_library: Option<&Path>,
    node_capabilities: &PackedNodeCapabilities,
) -> Result<PathBuf, CliError> {
    if ctx.host_kind().is_no_std() {
        return super::no_std_host::compile_no_std_host(ctx);
    }
    if ctx.target == TargetPlatform::Bare {
        return Err(CliError::BareHostPending);
    }
    if !ctx.host_plugins.is_empty() {
        let plugins = ctx.host_plugins.clone();
        return super::embedded_host::compile_embedded_host_runtime(
            ctx,
            &plugins,
            shader_library,
            node_capabilities,
        );
    }

    let target_triple = ctx.rust_target().to_string();
    eprintln!(
        "  target: {}{}",
        target_triple,
        if ctx.is_server() { " (server)" } else { "" }
    );

    let is_host = runtime_uses_host_target(ctx.target, ctx.is_server());
    let uses_host_default_layout =
        cargo_uses_host_default_layout(is_host, ctx.profile, &ctx.manifest.build.release);
    let profile_dir = if ctx.profile.cargo_profile() == "dev" {
        "debug"
    } else {
        ctx.profile.cargo_profile()
    };

    // Ordinary host-platform builds reuse the engine workspace's target
    // directory and omit `--target`. Recompiling std requires an explicit
    // target, so that opt-in follows the cross-build layout in the project's
    // private target directory.
    let (target_dir, cargo_artifact_dir) = if uses_host_default_layout {
        let ws_target = workspace_root().join("target");
        let artifact = ws_target.join(profile_dir);
        (ws_target, artifact)
    } else {
        let out = super::runtime_cache::engine_source_cache(
            &ctx.build_dir.join("runtime"),
            &workspace_root(),
        )?;
        let artifact = out.join(&target_triple).join(profile_dir);
        (out, artifact)
    };
    std::fs::create_dir_all(&target_dir)?;
    // Cargo serializes writes to the shared target directory, but releases its
    // lock before this process can snapshot the feature-specific top-level bin.
    let _host_build_lock = if uses_host_default_layout {
        Some(acquire_host_runtime_build_lock(&target_dir, profile_dir)?)
    } else {
        None
    };

    remove_runtime_build_receipt(&ctx.build_dir)?;
    let cargo_package = runtime_cargo_package(ctx.target)?;
    let cargo_subcommand = runtime_cargo_subcommand(ctx.target)?;
    let mut command = std::process::Command::new("cargo");
    acacia_engine_identity::capture::configure(&mut command, &ctx.engine_identity)
        .map_err(CliError::Other)?;
    command
        .arg(cargo_subcommand)
        .arg("--locked")
        .arg("--manifest-path")
        .arg(workspace_root().join("Cargo.toml"))
        .arg("-p")
        .arg(cargo_package)
        // Engine-package selection owns the runtime's capability surface at the
        // game-compile boundary: strip the crate's own defaults (the always-on
        // `scripting` host) and re-add only the features the resolved packages
        // ask for. When the project enables the `acacia-script-cs` package, its
        // `scripting` feature is in the explicit list below, so a default build
        // is unchanged; opting the package out drops the scripting host.
        .arg("--no-default-features")
        .args(runtime_cargo_target_args(ctx.target)?);
    if uses_host_default_layout {
        // The host artifact path above assumes Cargo's host-default layout, so
        // an inherited CARGO_BUILD_TARGET must not fork the build into
        // `target/<triple>/<profile>` behind its back.
        command.env_remove("CARGO_BUILD_TARGET");
    } else {
        command.arg("--target").arg(&target_triple);
    }
    command
        .arg("--profile")
        .arg(ctx.profile.cargo_profile())
        .arg("--target-dir")
        .arg(&target_dir);
    append_explicit_jobs(&mut command);
    let mut features =
        runtime_cargo_features_for_build(&ctx.engine_packages, ctx.is_server(), ctx.target);
    features.extend(dynamic_plugin_cargo_features(
        !ctx.native_plugin_outputs.is_empty(),
        ctx.profile,
        ctx.manifest.build.features.hot_reload,
    ));
    features.extend(build_features_cargo_features(
        &ctx.manifest.build.features,
        ctx.profile,
    ));
    if let Some(feature) = audio_web_worklet_cargo_feature(&ctx.manifest.build.features, ctx.target)
    {
        features.push(feature.to_string());
    }
    if let Some(feature) = node_reference_cargo_feature(
        ctx.manifest.build.features.node_references,
        node_capabilities,
        ctx.profile,
    )? {
        features.push(feature);
    }
    if let Some(feature) =
        content_compression_cargo_feature(&ctx.manifest.build.release, ctx.profile)
    {
        features.push(feature.to_string());
    }
    let cargo_features = runtime_cargo_feature_arg(ctx.target, &features)?;
    if let Some(features) = cargo_features.as_deref() {
        command.arg("--features").arg(features);
    }
    if let Some(shader_library) = shader_library {
        command.env("ACACIA_SHADER_LIBRARY_PATH", shader_library);
    }
    configure_runtime_build_env(ctx.target, &target_triple, &mut command)?;
    // Release cargo profile knobs from the project's `[build.release]`,
    // injected as `CARGO_PROFILE_RELEASE_*` overrides: a configured project
    // reshapes the profile without touching the engine workspace manifest,
    // and default knobs (equal to the manifest values) change nothing.
    if ctx.profile == BuildProfile::Release {
        for (key, value) in release_profile_cargo_env(&ctx.manifest.build.release, ctx.host_kind())
        {
            command.env(key, value);
        }
        for (key, value) in release_build_std_env(&ctx.manifest.build.release, ctx.host_kind()) {
            command.env(key, value);
        }
        apply_release_rustflags(
            &ctx.manifest.build.release,
            &ctx.resolved_target,
            ctx.manifest.build.features.audio_web_worklet,
            &mut command,
        );
    }

    let status = command
        .status()
        .map_err(|e| CliError::Other(format!("failed to run cargo build: {e}")))?;

    if !status.success() {
        return Err(CliError::Other(format!("cargo build failed ({status})")));
    }

    let artifact_dir = if is_host {
        let snapshot_dir = ctx.build_dir.join("runtime");
        snapshot_host_runtime_artifact(ctx.target, &cargo_artifact_dir, &snapshot_dir)?;
        snapshot_dir
    } else {
        cargo_artifact_dir
    };
    write_runtime_build_receipt(
        ctx,
        cargo_package,
        cargo_subcommand,
        cargo_features.as_deref(),
    )?;

    eprintln!("  runtime compiled to {}", artifact_dir.display());
    Ok(artifact_dir)
}

pub(super) fn remove_runtime_build_receipt(build_dir: &Path) -> Result<(), CliError> {
    let path = build_dir.join(RUNTIME_BUILD_RECEIPT);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn write_runtime_build_receipt(
    ctx: &BuildContext,
    package: &str,
    subcommand: &str,
    cargo_features: Option<&str>,
) -> Result<(), CliError> {
    acacia_engine_identity::capture::require_unchanged(&workspace_root(), &ctx.engine_identity)
        .map_err(CliError::Other)?;
    let build_dir = &ctx.build_dir;
    let receipt = RuntimeBuildReceipt {
        engine_identity: ctx.engine_identity.clone(),
        version: RUNTIME_BUILD_RECEIPT_VERSION,
        package: package.to_string(),
        subcommand: subcommand.to_string(),
        locked: true,
        // The runtime is always compiled with `--no-default-features`; its
        // capability surface is driven entirely by the explicit package-derived
        // feature list (see step_compile_runtime).
        default_features: false,
        cargo_features: cargo_features.map(str::to_string),
    };
    let encoded = toml::to_string_pretty(&receipt)
        .map_err(|error| CliError::Other(format!("serialize runtime build receipt: {error}")))?;
    std::fs::create_dir_all(build_dir)?;
    std::fs::write(build_dir.join(RUNTIME_BUILD_RECEIPT), encoded)?;
    Ok(())
}

const HEADLESS_RUNTIME_FEATURE_EXCLUSIONS: &[&str] = &[
    "acacia-input",
    "acacia-window",
    "acacia-rendering",
    "acacia-rendering2d",
    "acacia-rendering3d",
    "acacia-ui",
    "acacia-audio",
    "acacia-video",
    "acacia-terrain3d",
    "acacia-cloth",
    "acacia-particles2d",
    "acacia-particles3d",
];

pub(super) fn runtime_uses_host_target(target: TargetPlatform, server: bool) -> bool {
    let platform_matches = if server {
        target.is_native_host()
    } else {
        target == TargetPlatform::detect_host()
    };
    platform_matches && runtime_target_abi_matches_host(target, host_rust_target_environment())
}

pub(super) fn runtime_target_abi_matches_host(
    target: TargetPlatform,
    host_environment: &str,
) -> bool {
    target != TargetPlatform::Windows || host_environment == "gnu"
}

fn host_rust_target_environment() -> &'static str {
    if cfg!(target_env = "msvc") {
        "msvc"
    } else if cfg!(target_env = "gnu") {
        "gnu"
    } else {
        ""
    }
}

pub(super) fn acquire_host_runtime_build_lock(
    target_dir: &Path,
    profile_dir: &str,
) -> Result<File, CliError> {
    let lock_path = target_dir.join(format!(".acacia-runtime-{profile_dir}.lock"));
    let lock_file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)?;
    lock_file.lock().map_err(|error| {
        CliError::Other(format!(
            "failed to lock host runtime build at {}: {error}",
            lock_path.display()
        ))
    })?;
    Ok(lock_file)
}

pub(super) fn snapshot_host_runtime_artifact(
    target: TargetPlatform,
    cargo_artifact_dir: &Path,
    snapshot_dir: &Path,
) -> Result<PathBuf, CliError> {
    let filename = match target {
        TargetPlatform::Windows => "acacia-runtime.exe",
        TargetPlatform::Linux
        | TargetPlatform::SteamOS
        | TargetPlatform::Fedora
        | TargetPlatform::Ubuntu
        | TargetPlatform::MacOS => "acacia-runtime",
        TargetPlatform::Android
        | TargetPlatform::Ios
        | TargetPlatform::IosSimulator
        | TargetPlatform::Web => {
            return Err(CliError::Other(format!(
                "target '{}' has no host runtime executable",
                target.package_token()
            )))
        }
        TargetPlatform::Bare => return Err(CliError::BareHostPending),
    };
    let source = cargo_artifact_dir.join(filename);
    if !source.is_file() {
        return Err(CliError::Other(format!(
            "host runtime artifact not found at {}",
            source.display()
        )));
    }

    std::fs::create_dir_all(snapshot_dir)?;
    let snapshot = snapshot_dir.join(filename);
    std::fs::copy(&source, &snapshot)?;
    Ok(snapshot)
}

fn runtime_feature_is_enabled_for_build(feature: &str, headless: bool) -> bool {
    !headless || !HEADLESS_RUNTIME_FEATURE_EXCLUSIONS.contains(&feature)
}

pub(super) fn runtime_engine_package_ids_for_build(
    packages: &ResolvedEnginePackages,
    headless: bool,
) -> Vec<&str> {
    packages
        .enabled()
        .iter()
        .map(String::as_str)
        .filter(|package| {
            let features = runtime_cargo_features_for_package(package);
            features.is_empty()
                || features
                    .iter()
                    .any(|feature| runtime_feature_is_enabled_for_build(feature, headless))
        })
        .collect()
}

pub(super) fn runtime_cargo_features_for_build(
    packages: &ResolvedEnginePackages,
    server: bool,
    target: TargetPlatform,
) -> Vec<String> {
    let mut features = Vec::new();
    let mut seen_features = HashSet::new();
    for package in packages.enabled() {
        let package_features = if server {
            server_runtime_cargo_features_for_package(package)
        } else {
            runtime_cargo_features_for_package(package)
        };
        for feature in package_features {
            if seen_features.insert(*feature) {
                features.push((*feature).to_string());
            }
        }
    }
    if server {
        features.push("server".to_string());
    }
    if target == TargetPlatform::Web {
        features.push("web".to_string());
    }
    features
}

/// `[build.features]` knob-derived cargo features for the game runtime graph,
/// appended to the package-derived list by every graph that compiles
/// `acacia-runtime` for a game (the engine workspace graph and the generated
/// embedded-host workspace).
///
/// Size-only knobs trim release builds while capabilities that projects may
/// disable in either profile follow their knob directly. The default values
/// re-add every feature, keeping an unconfigured build on the full surface.
pub(super) fn build_features_cargo_features(
    features: &BuildFeaturesSection,
    profile: BuildProfile,
) -> Vec<String> {
    let release = profile == BuildProfile::Release;
    let mut list = Vec::new();
    if features.platform_accessibility {
        list.push("platform-accessibility".to_string());
    }
    for (enabled, name) in [
        (features.linux_x11, "linux-x11"),
        (features.linux_wayland, "linux-wayland"),
        (
            features.linux_wayland && features.linux_decorations,
            "linux-decorations",
        ),
    ] {
        if enabled {
            list.push(name.to_string());
        }
    }
    if features.async_loading {
        list.push("async-loading".to_string());
    }
    if features.submit_validation {
        list.push("submit-validation".to_string());
    }
    if !release || features.runtime_codecs {
        // Weak forward to acacia-image: a no-op for graphs (headless server)
        // that never enable the image crate.
        list.push("runtime-codecs".to_string());
    }
    if !release || features.gamepad {
        // Weak forward to acacia-input's `gilrs` feature: a no-op for graphs
        // (headless server) that never enable the input crate.
        list.push("gamepad".to_string());
    }
    if !release || features.parallel {
        // Threaded phase execution and render-graph recording. Strong forward
        // to acacia-ecs and weak to acacia-render, and the only thing that
        // links rayon into a game: neither crate carries `parallel` in its own
        // `default`. Off, both fall back to the sequential paths no-`std`
        // targets already take.
        list.push("parallel".to_string());
    }
    if !release || features.input_maps {
        // The input action-map layer. Weak forward to acacia-input, a no-op
        // for graphs (headless server) that never enable the input crate.
        // Off, acacia-input still polls providers and maintains `raw_state`,
        // so raw-control reads are unaffected while the serde deserializer
        // tree for an input config asset leaves the binary.
        list.push("input-maps".to_string());
    }
    if !release || features.lockfree_handles {
        // The lock-free asset handle payload slot. Strong forward to
        // acacia-loader, whose runtime-graph edges all disable defaults. Off,
        // the slot is the `parking_lot` `RwLock` cell the no-`std` build takes
        // and `arc-swap` leaves the binary; asset payload reads pay one
        // uncontended atomic and behave identically otherwise.
        list.push("lockfree-handles".to_string());
    }
    if !release || features.concurrent_assets {
        // Sharded asset maps and MPMC load/event queues. Strong forward to
        // acacia-loader. Off, the registry is a lock around a `HashMap` and a
        // `VecDeque` with the same semantics, and `dashmap` and `flume` leave
        // the binary.
        list.push("concurrent-registry".to_string());
    }
    if !release || features.audio_vorbis {
        // The Vorbis sample decoder. Weak forward to acacia-audio, a no-op
        // for graphs that never enable the audio package. Off, `lewton`
        // and `ogg` leave the binary and an `.ogg` clip fails to load with
        // an error naming the knob; importing that codec is unaffected.
        list.push("audio-vorbis".to_string());
    }
    if !release || features.audio_wav {
        // The WAV sample decoder. Same shape as `audio_vorbis`; off,
        // `hound` leaves the binary.
        list.push("audio-wav".to_string());
    }
    for (enabled, feature) in [
        (features.audio_flac, "audio-flac"),
        (features.audio_mp3, "audio-mp3"),
        (features.audio_opus, "audio-opus"),
        (features.audio_qoa, "audio-qoa"),
        (features.audio_convolution, "audio-convolution"),
    ] {
        if !release || enabled {
            list.push(feature.to_string());
        }
    }
    if features.audio_hrtf {
        list.push("audio-hrtf".to_string());
    }
    if !release {
        // RUST_LOG env-filter for the boot subscriber. Dev-only, not a
        // [build.features] knob: a shipped game has no dev shell to set
        // RUST_LOG from, and leaving it off evicts tracing-subscriber's
        // matcher stack (regex-automata + regex-syntax) from release
        // binaries; those boot with a plain info-level subscriber.
        list.push("env-filter".to_string());
    }
    if release {
        // Static release log ceiling: tracing keeps the least verbose
        // release_max_level_* feature, so these only tighten the workspace's
        // release_max_level_info pin. Levels at or above info are inert and
        // add no feature (the default build's inputs stay untouched); dev
        // builds compile with debug_assertions, where release_max_level_*
        // never applies, so they never pass one.
        match features.tracing_level {
            TracingLevel::Off => list.push("tracing-max-off".to_string()),
            TracingLevel::Error => list.push("tracing-max-error".to_string()),
            TracingLevel::Warn => list.push("tracing-max-warn".to_string()),
            TracingLevel::Info | TracingLevel::Debug | TracingLevel::Trace => {}
        }
    }
    list
}

pub(super) fn audio_web_worklet_cargo_feature(
    features: &BuildFeaturesSection,
    target: TargetPlatform,
) -> Option<&'static str> {
    (features.audio_web_worklet && target == TargetPlatform::Web).then_some("audio-web-worklet")
}

pub(super) fn dynamic_plugin_cargo_features(
    has_dynamic_plugins: bool,
    profile: BuildProfile,
    hot_reload: bool,
) -> Vec<String> {
    if !has_dynamic_plugins {
        return Vec::new();
    }
    let mut features = vec!["native-plugin-dylib".to_string()];
    if profile == BuildProfile::Dev && hot_reload {
        features.push("hot-reload".to_string());
    }
    features
}

/// Select the one decoder matching the content groups emitted for this build.
/// `none` intentionally has no Cargo feature and therefore no codec dependency.
pub(super) fn content_compression_cargo_feature(
    release: &BuildReleaseSection,
    profile: BuildProfile,
) -> Option<&'static str> {
    let compression = if profile == BuildProfile::Dev {
        PackCompression::Lz4
    } else {
        release.pack_compression
    };
    match compression {
        PackCompression::None => None,
        PackCompression::Lz4 => Some("content-lz4"),
        PackCompression::Zstd => Some("content-zstd"),
    }
}

pub(super) fn runtime_cargo_package(target: TargetPlatform) -> Result<&'static str, CliError> {
    Ok(match target {
        TargetPlatform::Android
        | TargetPlatform::Ios
        | TargetPlatform::IosSimulator
        | TargetPlatform::Web => "acacia-runtime-cdylib",
        TargetPlatform::Windows
        | TargetPlatform::Linux
        | TargetPlatform::SteamOS
        | TargetPlatform::Fedora
        | TargetPlatform::Ubuntu
        | TargetPlatform::MacOS => "acacia-runtime",
        TargetPlatform::Bare => return Err(CliError::BareHostPending),
    })
}

pub(super) fn runtime_cargo_feature_arg(
    target: TargetPlatform,
    features: &[String],
) -> Result<Option<String>, CliError> {
    let package = runtime_cargo_package(target)?;
    Ok((!features.is_empty()).then(|| {
        if package == "acacia-runtime-cdylib" {
            features
                .iter()
                .map(|feature| format!("acacia-runtime/{feature}"))
                .collect::<Vec<_>>()
                .join(",")
        } else {
            features.join(",")
        }
    }))
}

// iOS builds the runtime through `cargo rustc` (not `cargo build`) so that
// `runtime_cargo_target_args` can pass `--crate-type staticlib`, restricting the
// build to the single archive the generated Xcode project consumes. Every other
// target uses `cargo build`.
pub(super) fn runtime_cargo_subcommand(target: TargetPlatform) -> Result<&'static str, CliError> {
    Ok(match target {
        TargetPlatform::Ios | TargetPlatform::IosSimulator => "rustc",
        TargetPlatform::Bare => return Err(CliError::BareHostPending),
        TargetPlatform::Windows
        | TargetPlatform::Linux
        | TargetPlatform::SteamOS
        | TargetPlatform::Fedora
        | TargetPlatform::Ubuntu
        | TargetPlatform::MacOS
        | TargetPlatform::Android
        | TargetPlatform::Web => "build",
    })
}

pub(super) fn runtime_cargo_target_args(
    target: TargetPlatform,
) -> Result<Vec<&'static str>, CliError> {
    Ok(match target {
        // iOS links the runtime statically into the app binary (the Xcode
        // project force-loads `libacacia_runtime.a`), so only the staticlib is
        // needed. `acacia-runtime-cdylib` also declares a `cdylib`, but its
        // `-dynamiclib` link fails on iOS: `NativeAotRuntime::from_static` binds
        // the managed NativeAOT entry points as `extern "C"` symbols that are
        // resolved only at the final app link (against `GameAssembly.a`), never
        // during this Rust build. `cargo rustc --crate-type staticlib` overrides
        // the manifest crate-type list and skips that unused, failing cdylib.
        TargetPlatform::Ios | TargetPlatform::IosSimulator => {
            vec!["--lib", "--crate-type", "staticlib"]
        }
        // Android needs the cdylib (`libacacia_runtime.so`) for JNI loading.
        TargetPlatform::Android => vec!["--lib"],
        TargetPlatform::Web => vec!["--lib"],
        TargetPlatform::Windows
        | TargetPlatform::Linux
        | TargetPlatform::SteamOS
        | TargetPlatform::Fedora
        | TargetPlatform::Ubuntu
        | TargetPlatform::MacOS => {
            vec!["--bin", "acacia-runtime"]
        }
        TargetPlatform::Bare => return Err(CliError::BareHostPending),
    })
}
